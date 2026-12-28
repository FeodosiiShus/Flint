use gpui::{
    Action, Anchor, ClickEvent, CursorStyle, Entity, OwnedMenu, OwnedMenuItem, Subscription,
    actions,
};
use settings::{Settings, SettingsStore};
use workspace::AccessibleMode;

use schemars::JsonSchema;
use serde::Deserialize;

use smallvec::SmallVec;
use ui::{
    ButtonLike, ContextMenu, PopoverMenu, PopoverMenuHandle, Tooltip, prelude::*, tab_row_button,
};

use crate::title_bar_settings::TitleBarSettings;

const MENU_WORD_PADDING: Pixels = px(8.);
const MENU_WORD_GROUP: &str = "application_menu_word";

actions!(
    app_menu,
    [
        /// Activates the menu on the right in the client-side application menu.
        ///
        /// Does not apply to platform menu bars (e.g. on macOS).
        ActivateMenuRight,
        /// Activates the menu on the left in the client-side application menu.
        ///
        /// Does not apply to platform menu bars (e.g. on macOS).
        ActivateMenuLeft
    ]
);

/// Opens the named menu in the client-side application menu.
///
/// Does not apply to platform menu bars (e.g. on macOS).
#[derive(Clone, Deserialize, JsonSchema, PartialEq, Default, Action)]
#[action(namespace = app_menu)]
pub struct OpenApplicationMenu(String);

#[cfg(not(target_os = "macos"))]
pub enum ActivateDirection {
    Left,
    Right,
}

#[derive(Clone)]
struct MenuEntry {
    menu: OwnedMenu,
    handle: PopoverMenuHandle<ContextMenu>,
}

pub struct ApplicationMenu {
    entries: SmallVec<[MenuEntry; 8]>,
    pending_menu_open: Option<String>,
    _settings_subscription: Subscription,
}

impl ApplicationMenu {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let menus = cx.get_menus().unwrap_or_default();

        let entries = Self::build_entries(menus);
        let settings_subscription =
            cx.observe_global::<SettingsStore>(move |_application_menu, cx| cx.notify());

        Self {
            entries,
            pending_menu_open: None,
            _settings_subscription: settings_subscription,
        }
    }

    fn build_entries(menus: Vec<OwnedMenu>) -> SmallVec<[MenuEntry; 8]> {
        menus
            .into_iter()
            .map(|menu| MenuEntry {
                menu,
                handle: PopoverMenuHandle::default(),
            })
            .collect()
    }

    fn sanitize_menu_items(items: Vec<OwnedMenuItem>) -> Vec<OwnedMenuItem> {
        let mut cleaned = Vec::new();
        let mut last_was_separator = false;

        for item in items {
            match item {
                OwnedMenuItem::Separator => {
                    if !last_was_separator {
                        cleaned.push(item);
                        last_was_separator = true;
                    }
                }
                OwnedMenuItem::Submenu(submenu) => {
                    // Skip empty submenus
                    if !submenu.items.is_empty() {
                        cleaned.push(OwnedMenuItem::Submenu(submenu));
                        last_was_separator = false;
                    }
                }
                item => {
                    cleaned.push(item);
                    last_was_separator = false;
                }
            }
        }

        // Remove trailing separator
        if let Some(OwnedMenuItem::Separator) = cleaned.last() {
            cleaned.pop();
        }

        cleaned
    }

    /// A system menu isn't drawn here. It is taken out first, so that the separators around it
    /// don't stay as two lines.
    fn drawn_items(items: Vec<OwnedMenuItem>) -> Vec<OwnedMenuItem> {
        let drawn = items
            .into_iter()
            .filter(|item| !matches!(item, OwnedMenuItem::SystemMenu(_)))
            .collect();
        Self::sanitize_menu_items(drawn)
    }

    fn build_menu_from_items(
        entry: MenuEntry,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<ContextMenu> {
        ContextMenu::build(window, cx, |menu, window, cx| {
            // Grab current focus handle so menu can shown items in context with the focused element
            let menu = menu.when_some(window.focused(cx), |menu, focused| menu.context(focused));
            let sanitized_items = Self::drawn_items(entry.menu.items);
            Self::extend_menu_with_items(menu, sanitized_items)
        })
    }

    fn extend_menu_with_items(menu: ContextMenu, items: Vec<OwnedMenuItem>) -> ContextMenu {
        items.into_iter().fold(menu, |menu, item| match item {
            OwnedMenuItem::Separator => menu.separator(),
            OwnedMenuItem::Action {
                name,
                action,
                checked,
                disabled,
                ..
            } => menu.action_checked_with_disabled(name, action, checked, disabled),
            OwnedMenuItem::Submenu(submenu) => {
                let label = submenu.name;
                let items = submenu.items;
                menu.submenu(label, move |menu, _, _| {
                    Self::extend_menu_with_items(menu, items.clone())
                })
            }
            OwnedMenuItem::SystemMenu(_) => {
                // A system menu doesn't make sense in this context, so ignore it
                menu
            }
        })
    }

    fn render_application_menu(&self, entry: &MenuEntry, cx: &App) -> impl IntoElement {
        let handle = entry.handle.clone();

        let menu_name = entry.menu.name.clone();
        let entry = entry.clone();

        // Application menu must have same ids as first menu item in standard menu
        div()
            .id(format!("{}-menu-item", menu_name))
            .occlude()
            .child(
                PopoverMenu::new(format!("{}-menu-popover", menu_name))
                    .menu(move |window, cx| {
                        Self::build_menu_from_items(entry.clone(), window, cx).into()
                    })
                    .trigger_with_tooltip(
                        tab_row_button(
                            IconButton::new(
                                SharedString::from(format!("{}-menu-trigger", menu_name)),
                                ui::IconName::Menu,
                            )
                            .chrome_region(ui::ChromeRegion::TitleBar)
                            .tab_index(0isize)
                            .aria_label("Application menu"),
                            cx,
                        ),
                        Tooltip::text("Open Application Menu"),
                    )
                    .anchor(Anchor::TopLeft)
                    .with_handle(handle),
            )
    }

    fn render_standard_menu(
        &self,
        entry: &MenuEntry,
        strong_label_color: Color,
    ) -> impl IntoElement {
        let current_handle = entry.handle.clone();

        let menu_name = entry.menu.name.clone();
        let entry = entry.clone();

        let all_handles: Vec<_> = self
            .entries
            .iter()
            .map(|entry| entry.handle.clone())
            .collect();

        let word = MenuWord::new(
            SharedString::from(format!("{}-menu-trigger", menu_name)),
            menu_name.clone(),
            strong_label_color,
        );

        div()
            .id(format!("{}-menu-item", menu_name))
            .occlude()
            .child(
                PopoverMenu::new(format!("{}-menu-popover", menu_name))
                    .menu(move |window, cx| {
                        Self::build_menu_from_items(entry.clone(), window, cx).into()
                    })
                    .trigger(word)
                    .anchor(Anchor::TopLeft)
                    .with_handle(current_handle.clone()),
            )
            .on_hover(move |hover_enter, window, cx| {
                if *hover_enter
                    && !current_handle.is_deployed()
                    && (open_menus_on_hover(cx)
                        || all_handles.iter().any(|handle| handle.is_deployed()))
                {
                    for handle in &all_handles {
                        handle.hide(cx);
                    }

                    // We need to defer this so that this menu handle can take focus from the previous menu
                    let handle = current_handle.clone();
                    window.defer(cx, move |window, cx| handle.show(window, cx));
                }
            })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn open_menu(
        &mut self,
        action: &OpenApplicationMenu,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.pending_menu_open = Some(action.0.clone());
    }

    #[cfg(not(target_os = "macos"))]
    pub fn navigate_menus_in_direction(
        &mut self,
        direction: ActivateDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_index = self
            .entries
            .iter()
            .position(|entry| entry.handle.is_deployed());
        let Some(current_index) = current_index else {
            // No menu is open, so there is nothing to switch between. Let the
            // arrow key continue to the title bar's toolbar navigation so it
            // can move focus between title bar controls. Without this, the
            // `left`/`right` bindings in the `ApplicationMenu` context would
            // silently swallow the key as a no-op.
            cx.propagate();
            return;
        };

        let next_index = match direction {
            ActivateDirection::Left => {
                if current_index == 0 {
                    self.entries.len() - 1
                } else {
                    current_index - 1
                }
            }
            ActivateDirection::Right => {
                if current_index == self.entries.len() - 1 {
                    0
                } else {
                    current_index + 1
                }
            }
        };

        self.entries[current_index].handle.hide(cx);

        // We need to defer this so that this menu handle can take focus from the previous menu
        let next_handle = self.entries[next_index].handle.clone();
        cx.defer_in(window, move |_, window, cx| next_handle.show(window, cx));
    }

    pub fn all_menus_shown(&self, cx: &mut Context<Self>) -> bool {
        show_menus(cx)
            || self.entries.iter().any(|entry| entry.handle.is_deployed())
            || self.pending_menu_open.is_some()
            // In accessible mode, keep the full menu bar expanded so every menu
            // is individually reachable and labeled for assistive technology.
            || cx.accessible_mode()
    }
}

#[derive(IntoElement)]
struct MenuWord {
    label_id: ElementId,
    label: SharedString,
    strong_label_color: Color,
    selected: bool,
    button: ButtonLike,
}

impl MenuWord {
    fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        strong_label_color: Color,
    ) -> Self {
        let label = label.into();
        let id: ElementId = id.into();
        let label_id: ElementId = (id.clone(), "label").into();
        let button = ButtonLike::new(id)
            .style(ButtonStyle::Subtle)
            .size(ButtonSize::Medium)
            .hug_content()
            .height(ui::TITLE_ROW_BUTTON_SIDE.into())
            .chrome_region(ui::ChromeRegion::TitleBar)
            .tab_index(0isize)
            .aria_label(label.clone());
        Self {
            label_id,
            label,
            strong_label_color,
            selected: false,
            button,
        }
    }
}

impl Clickable for MenuWord {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.button = self.button.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: CursorStyle) -> Self {
        self.button = self.button.cursor_style(cursor_style);
        self
    }
}

impl Toggleable for MenuWord {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self.button = self.button.toggle_state(selected);
        self
    }
}

impl RenderOnce for MenuWord {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let strong = self.strong_label_color.color(cx);
        let label_color = if self.selected {
            strong
        } else {
            Color::Muted.color(cx)
        };
        let label = div()
            .id(self.label_id)
            .text_ui(cx)
            .font_weight(theme::theme_settings(cx).ui_font(cx).weight)
            .text_color(label_color)
            .when(!self.selected, move |label| {
                label.group_hover(MENU_WORD_GROUP, move |style| style.text_color(strong))
            })
            .child(self.label);
        div().group(MENU_WORD_GROUP).flex_none().child(
            self.button.child(
                h_flex()
                    .h_full()
                    .px(MENU_WORD_PADDING)
                    .items_center()
                    .child(label),
            ),
        )
    }
}

pub(crate) fn show_menus(cx: &mut App) -> bool {
    TitleBarSettings::get_global(cx).show_menus
        && (cfg!(not(target_os = "macos")) || option_env!("ZED_USE_CROSS_PLATFORM_MENU").is_some())
}

pub(crate) fn open_menus_on_hover(cx: &mut App) -> bool {
    TitleBarSettings::get_global(cx).open_menus_on_hover
}

impl Render for ApplicationMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all_menus_shown = self.all_menus_shown(cx);

        if let Some(pending_menu_open) = self.pending_menu_open.take()
            && let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.menu.name == pending_menu_open && !entry.handle.is_deployed())
        {
            let handle_to_show = entry.handle.clone();
            let handles_to_hide: Vec<_> = self
                .entries
                .iter()
                .filter(|e| e.menu.name != pending_menu_open && e.handle.is_deployed())
                .map(|e| e.handle.clone())
                .collect();

            if handles_to_hide.is_empty() {
                // We need to wait for the next frame to show all menus first,
                // before we can handle show/hide operations
                window.on_next_frame(move |window, cx| {
                    for handle in &handles_to_hide {
                        handle.hide(cx);
                    }
                    window.defer(cx, move |window, cx| handle_to_show.show(window, cx));
                });
            } else {
                // Since menus are already shown, we can directly handle show/hide operations
                for handle in &handles_to_hide {
                    handle.hide(cx);
                }
                cx.defer_in(window, move |_, window, cx| handle_to_show.show(window, cx));
            }
        }

        let app: &App = cx;
        let closed_menu = (!all_menus_shown && !self.entries.is_empty())
            .then(|| self.render_application_menu(&self.entries[0], app));
        let strong_label_color = Color::Custom(ui::strong_text(app));
        div()
            .key_context("ApplicationMenu")
            .flex()
            .flex_row()
            .children(closed_menu)
            .when(all_menus_shown, |this| {
                this.children(
                    self.entries
                        .iter()
                        .map(|entry| self.render_standard_menu(entry, strong_label_color)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Action, Menu, MenuItem, OwnedMenu, OwnedMenuItem, TestAppContext, UpdateGlobal};
    use settings::SettingsStore;

    use crate::application_menu::{ApplicationMenu, MenuEntry, OpenApplicationMenu};

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    fn owned_menu(name: &str, item_name: &str) -> OwnedMenu {
        OwnedMenu {
            name: name.into(),
            disabled: false,
            items: vec![OwnedMenuItem::Action {
                name: item_name.to_string(),
                action: OpenApplicationMenu(String::new()).boxed_clone(),
                os_action: None,
                checked: false,
                disabled: false,
            }],
        }
    }

    fn has_item(entries: &[MenuEntry], menu_name: &str, item_name: &str) -> bool {
        entries.iter().any(|entry| {
            entry.menu.name == menu_name
                && entry.menu.items.iter().any(
                    |item| matches!(item, OwnedMenuItem::Action { name, .. } if name == item_name),
                )
        })
    }

    fn menu_entry<'a>(entries: &'a [MenuEntry], menu_name: &str) -> &'a MenuEntry {
        entries
            .iter()
            .find(|entry| entry.menu.name == menu_name)
            .expect("expected menu")
    }

    fn view_menu() -> Menu {
        Menu {
            name: "View".into(),
            items: vec![MenuItem::action(
                "Diagnostics",
                OpenApplicationMenu(String::new()),
            )],
            disabled: false,
        }
    }

    #[test]
    fn test_build_entries_reflects_current_menu_data() {
        let with_project_panel =
            ApplicationMenu::build_entries(vec![owned_menu("View", "Project Panel")]);
        assert!(has_item(&with_project_panel, "View", "Project Panel"));

        let without_project_panel =
            ApplicationMenu::build_entries(vec![owned_menu("View", "Diagnostics")]);
        assert!(!has_item(&without_project_panel, "View", "Project Panel"));
    }

    #[gpui::test]
    fn test_entries_preserve_deployed_menu_on_unrelated_settings_change(cx: &mut TestAppContext) {
        init_test(cx);

        cx.update(|cx| {
            cx.set_menus(vec![
                Menu::new("Zed").items([MenuItem::action(
                    "Settings",
                    OpenApplicationMenu(String::new()),
                )]),
                view_menu(),
            ]);
        });

        let (app_menu, cx) = cx.add_window_view(|window, cx| ApplicationMenu::new(window, cx));

        let zed_handle = cx.update(|window, cx| {
            let zed_handle = app_menu.read_with(cx, |app_menu, _| {
                menu_entry(&app_menu.entries, "Zed").handle.clone()
            });
            zed_handle.show(window, cx);
            zed_handle
        });
        cx.run_until_parked();
        assert!(zed_handle.is_deployed());

        cx.update(|window, cx| {
            let view_handle = app_menu.read_with(cx, |app_menu, _| {
                menu_entry(&app_menu.entries, "View").handle.clone()
            });
            zed_handle.hide(cx);
            view_handle.show(window, cx);
        });
        cx.run_until_parked();
        assert!(!zed_handle.is_deployed());

        assert!(app_menu.read_with(cx, |app_menu, _| {
            menu_entry(&app_menu.entries, "View").handle.is_deployed()
        }));

        cx.update(|_, cx| {
            SettingsStore::update_global(cx, |_, _| {});
        });
        cx.run_until_parked();

        assert!(app_menu.read_with(cx, |app_menu, _| {
            menu_entry(&app_menu.entries, "View").handle.is_deployed()
        }));
    }

    fn action_item(name: &str) -> OwnedMenuItem {
        OwnedMenuItem::Action {
            name: name.to_string(),
            action: OpenApplicationMenu(String::new()).boxed_clone(),
            os_action: None,
            checked: false,
            disabled: false,
        }
    }

    fn submenu(name: &str, items: Vec<OwnedMenuItem>) -> OwnedMenuItem {
        OwnedMenuItem::Submenu(OwnedMenu {
            name: name.to_string().into(),
            disabled: false,
            items,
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

    fn separator() -> OwnedMenuItem {
        OwnedMenuItem::Separator
    }

    #[test]
    fn sanitized_menus_drop_repeated_and_trailing_separators_and_empty_submenus() {
        for (items, expected) in [
            (vec![], vec![]),
            (vec![separator()], vec![]),
            (vec![separator(), separator()], vec![]),
            (vec![action_item("Open")], vec!["Open"]),
            (
                vec![
                    action_item("Open"),
                    separator(),
                    separator(),
                    action_item("Close"),
                ],
                vec!["Open", "-", "Close"],
            ),
            (
                vec![action_item("Open"), separator(), separator()],
                vec!["Open"],
            ),
            (vec![separator(), action_item("Open")], vec!["-", "Open"]),
            (
                vec![
                    action_item("Open"),
                    separator(),
                    submenu("Recent", Vec::new()),
                    separator(),
                    action_item("Quit"),
                ],
                vec!["Open", "-", "Quit"],
            ),
            (
                vec![
                    submenu("Recent", vec![action_item("flint")]),
                    separator(),
                    submenu("Empty", Vec::new()),
                ],
                vec!["Recent>"],
            ),
            (
                vec![
                    OwnedMenuItem::SystemMenu(gpui::OwnedOsMenu {
                        name: "Services".into(),
                        menu_type: gpui::SystemMenuType::Services,
                    }),
                    separator(),
                ],
                vec!["system Services"],
            ),
            (
                vec![action_item("Ünïcödé…"), separator(), action_item("")],
                vec!["Ünïcödé…", "-", ""],
            ),
        ] {
            let description = describe(&items);
            assert_eq!(
                describe(&ApplicationMenu::sanitize_menu_items(items)),
                expected,
                "{description:?}"
            );
        }
    }

    #[test]
    fn a_skipped_system_menu_leaves_one_separator() {
        let services = OwnedMenuItem::SystemMenu(gpui::OwnedOsMenu {
            name: "Services".into(),
            menu_type: gpui::SystemMenuType::Services,
        });
        let items = vec![
            action_item("Open"),
            separator(),
            services,
            separator(),
            action_item("Quit"),
        ];

        assert_eq!(
            describe(&ApplicationMenu::drawn_items(items)),
            ["Open", "-", "Quit"]
        );
    }

    #[test]
    fn sanitizing_keeps_the_items_inside_a_submenu_as_they_are() {
        let sanitized = ApplicationMenu::sanitize_menu_items(vec![submenu(
            "Recent",
            vec![separator(), separator(), action_item("flint"), separator()],
        )]);
        let [OwnedMenuItem::Submenu(menu)] = sanitized.as_slice() else {
            panic!("expected one submenu, got {:?}", describe(&sanitized));
        };
        assert_eq!(describe(&menu.items), ["-", "-", "flint", "-"]);
    }

    #[test]
    fn sanitizing_twice_changes_nothing_more() {
        let items = vec![
            separator(),
            action_item("Open"),
            separator(),
            separator(),
            submenu("Empty", Vec::new()),
            separator(),
            action_item("Quit"),
            separator(),
        ];
        let once = ApplicationMenu::sanitize_menu_items(items);
        let described_once = describe(&once);
        assert_eq!(described_once, ["-", "Open", "-", "Quit"]);
        assert_eq!(
            describe(&ApplicationMenu::sanitize_menu_items(once)),
            described_once
        );
    }

    #[test]
    fn menu_entries_keep_the_order_and_names_of_the_menus() {
        let entries = ApplicationMenu::build_entries(vec![
            owned_menu("Flint", "About"),
            owned_menu("File", "Open"),
            owned_menu("ヘルプ", "Docs"),
        ]);
        let names: Vec<&str> = entries
            .iter()
            .map(|entry| entry.menu.name.as_ref())
            .collect();
        assert_eq!(names, ["Flint", "File", "ヘルプ"]);
        assert!(entries.iter().all(|entry| !entry.handle.is_deployed()));
        assert_eq!(ApplicationMenu::build_entries(Vec::new()).len(), 0);
    }
}

#[cfg(test)]
#[path = "application_menu_deep_tests.rs"]
mod application_menu_deep_tests;
