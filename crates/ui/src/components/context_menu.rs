use crate::{
    ButtonCommon, ButtonStyle, IconButtonShape, KeyBinding, ListItem, ListItemSpacing,
    POPUP_MENU_METRICS, PopupRowMetrics, PopupRowStyle, SurfaceMotion, Tooltip, prelude::*,
    utils::WithRemSize,
};
use gpui::{
    Action, Anchor, AnyElement, App, Bounds, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Role, ScrollHandle, Size, Subscription, Task, TaskExt, anchored, canvas, prelude::*, px,
    relative,
};
use menu::{SelectChild, SelectFirst, SelectLast, SelectNext, SelectParent, SelectPrevious};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};
use theme::BufferLineHeight;
use web_time::Instant;

const MENU_WINDOW_MARGIN: Pixels = px(8.);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SubmenuOpenTrigger {
    Pointer,
    Keyboard,
}

struct OpenSubmenu {
    item_index: usize,
    entity: Entity<ContextMenu>,
    trigger_bounds: Option<Bounds<Pixels>>,
    offset: Option<Pixels>,
    flip_left: bool,
    _dismiss_subscription: Subscription,
}

enum SubmenuState {
    Closed,
    Open(OpenSubmenu),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum HoverTarget {
    #[default]
    None,
    MainMenu,
    Submenu,
}

pub enum ContextMenuItem {
    Separator,
    Header(SharedString),
    /// title, link_label, link_url
    HeaderWithLink(SharedString, SharedString, SharedString), // This could be folded into header
    Label(SharedString),
    Entry(ContextMenuEntry),
    CustomEntry {
        entry_render: Box<dyn Fn(&mut Window, &mut App) -> AnyElement>,
        handler: Rc<dyn Fn(Option<&FocusHandle>, &mut Window, &mut App)>,
        selectable: bool,
        documentation_aside: Option<DocumentationAside>,
    },
    Submenu {
        label: SharedString,
        icon: Option<IconName>,
        icon_color: Option<Color>,
        builder: Rc<dyn Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu>,
    },
}

impl ContextMenuItem {
    pub fn custom_entry(
        entry_render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        handler: impl Fn(&mut Window, &mut App) + 'static,
        documentation_aside: Option<DocumentationAside>,
    ) -> Self {
        Self::CustomEntry {
            entry_render: Box::new(entry_render),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            selectable: true,
            documentation_aside,
        }
    }
}

pub struct ContextMenuEntry {
    toggle: Option<(IconPosition, bool)>,
    label: SharedString,
    icon: Option<IconName>,
    custom_icon_path: Option<SharedString>,
    custom_icon_svg: Option<SharedString>,
    icon_position: IconPosition,
    icon_size: IconSize,
    icon_color: Option<Color>,
    handler: Rc<dyn Fn(Option<&FocusHandle>, &mut Window, &mut App)>,
    secondary_handler: Option<Rc<dyn Fn(Option<&FocusHandle>, &mut Window, &mut App)>>,
    action: Option<Box<dyn Action>>,
    disabled: bool,
    documentation_aside: Option<DocumentationAside>,
    end_slot_icon: Option<IconName>,
    end_slot_title: Option<SharedString>,
    end_slot_handler: Option<Rc<dyn Fn(Option<&FocusHandle>, &mut Window, &mut App)>>,
    show_end_slot_on_hover: bool,
}

impl ContextMenuEntry {
    pub fn new(label: impl Into<SharedString>) -> Self {
        ContextMenuEntry {
            toggle: None,
            label: label.into(),
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_position: IconPosition::Start,
            icon_size: IconSize::Small,
            icon_color: None,
            handler: Rc::new(|_, _, _| {}),
            secondary_handler: None,
            action: None,
            disabled: false,
            documentation_aside: None,
            end_slot_icon: None,
            end_slot_title: None,
            end_slot_handler: None,
            show_end_slot_on_hover: false,
        }
    }

    pub fn toggleable(mut self, toggle_position: IconPosition, toggled: bool) -> Self {
        self.toggle = Some((toggle_position, toggled));
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn custom_icon_path(mut self, path: impl Into<SharedString>) -> Self {
        self.custom_icon_path = Some(path.into());
        self.custom_icon_svg = None; // Clear other icon sources if custom path is set
        self.icon = None;
        self
    }

    pub fn custom_icon_svg(mut self, svg: impl Into<SharedString>) -> Self {
        self.custom_icon_svg = Some(svg.into());
        self.custom_icon_path = None; // Clear other icon sources if custom path is set
        self.icon = None;
        self
    }

    pub fn icon_position(mut self, position: IconPosition) -> Self {
        self.icon_position = position;
        self
    }

    pub fn icon_size(mut self, icon_size: IconSize) -> Self {
        self.icon_size = icon_size;
        self
    }

    pub fn icon_color(mut self, icon_color: Color) -> Self {
        self.icon_color = Some(icon_color);
        self
    }

    pub fn toggle(mut self, toggle_position: IconPosition, toggled: bool) -> Self {
        self.toggle = Some((toggle_position, toggled));
        self
    }

    pub fn action(mut self, action: Box<dyn Action>) -> Self {
        self.action = Some(action);
        self
    }

    pub fn handler(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.handler = Rc::new(move |_, window, cx| handler(window, cx));
        self
    }

    pub fn secondary_handler(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.secondary_handler = Some(Rc::new(move |_, window, cx| handler(window, cx)));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn documentation_aside(
        mut self,
        side: DocumentationSide,
        render: impl Fn(&mut App) -> AnyElement + 'static,
    ) -> Self {
        self.documentation_aside = Some(DocumentationAside {
            side,
            render: Rc::new(render),
        });

        self
    }
}

impl FluentBuilder for ContextMenuEntry {}

impl From<ContextMenuEntry> for ContextMenuItem {
    fn from(entry: ContextMenuEntry) -> Self {
        ContextMenuItem::Entry(entry)
    }
}

pub struct ContextMenu {
    builder: Option<Rc<dyn Fn(Self, &mut Window, &mut Context<Self>) -> Self>>,
    items: Vec<ContextMenuItem>,
    focus_handle: FocusHandle,
    action_context: Option<FocusHandle>,
    selected_index: Option<usize>,
    delayed: bool,
    clicked: bool,
    end_slot_action: Option<Box<dyn Action>>,
    key_context: SharedString,
    _on_blur_subscription: Subscription,
    keep_open_on_confirm: bool,
    fixed_width: Option<DefiniteLength>,
    spacing: ListItemSpacing,
    main_menu: Option<Entity<ContextMenu>>,
    main_menu_observed_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    // Docs aide-related fields
    documentation_aside: Option<(usize, DocumentationAside)>,
    aside_trigger_bounds: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    // Submenu-related fields
    submenu_state: SubmenuState,
    hover_target: HoverTarget,
    /// Where the mouse was last seen on the row that opened the submenu.
    submenu_pointer_origin: Option<Point<Pixels>>,
    close_submenu_when_mouse_stops: Option<Task<()>>,
    scroll_handle: ScrollHandle,
    /// Tracks the bounds of the rows, whose indices are those of `items`.
    rows_handle: ScrollHandle,
    submenu_trigger_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    submenu_trigger_mouse_down: bool,
    ignore_blur_until: Option<Instant>,
    /// When set to true, the next on_focus_in callback will not automatically
    /// select an item. This prevents a visual flash where a submenu close in
    /// on_hover(false) returns focus to the main menu and on_focus_in
    /// re-selects the first item before the next on_hover(true) clears it.
    /// Always true when accessibility support is disabled.
    suppress_focus_selection: bool,
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum DocumentationSide {
    Left,
    Right,
}

#[derive(Clone)]
pub struct DocumentationAside {
    pub side: DocumentationSide,
    pub render: Rc<dyn Fn(&mut App) -> AnyElement>,
}

impl DocumentationAside {
    pub fn new(side: DocumentationSide, render: Rc<dyn Fn(&mut App) -> AnyElement>) -> Self {
        Self { side, render }
    }
}

impl Focusable for ContextMenu {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for ContextMenu {}

impl FluentBuilder for ContextMenu {}

impl ContextMenu {
    #[inline(always)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        build_menu: impl FnOnce(Self, &mut Window, &mut Context<Self>) -> Self,
    ) -> Self {
        let menu = Self::new_inner(window, cx);
        build_menu(menu, window, cx)
    }

    pub fn build(
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(Self, &mut Window, &mut Context<Self>) -> Self,
    ) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx, f))
    }

    /// Builds a [`ContextMenu`] that will stay open when making changes instead of closing after each confirmation.
    ///
    /// The main difference from [`ContextMenu::build`] is the type of the `builder`, as we need to be able to hold onto
    /// it to call it again.
    pub fn build_persistent(
        window: &mut Window,
        cx: &mut App,
        builder: impl Fn(Self, &mut Window, &mut Context<Self>) -> Self + 'static,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let builder = Rc::new(builder);

            let focus_handle = cx.focus_handle();
            let _on_blur_subscription = cx.on_blur(
                &focus_handle,
                window,
                |this: &mut ContextMenu, window, cx| {
                    if let Some(ignore_until) = this.ignore_blur_until {
                        if Instant::now() < ignore_until {
                            return;
                        } else {
                            this.ignore_blur_until = None;
                        }
                    }

                    if this.main_menu.is_none() {
                        if let SubmenuState::Open(open_submenu) = &this.submenu_state {
                            let submenu_focus = open_submenu.entity.read(cx).focus_handle.clone();
                            if submenu_focus.contains_focused(window, cx) {
                                return;
                            }
                        }
                    }

                    this.cancel(&menu::Cancel, window, cx)
                },
            );

            if window.is_a11y_enabled() {
                // See the note in `ContextMenu::new_inner`: select an item when the menu
                // opens so screen readers announce it instead of just "menu".
                cx.on_focus_in(&focus_handle, window, |this, window, cx| {
                    if this.selected_index.is_none() && !this.suppress_focus_selection {
                        this.select_toggled_or_first(window, cx);
                    }
                    this.suppress_focus_selection = false;
                })
                .detach();
            }

            (builder.clone())(
                Self {
                    builder: Some(builder),
                    items: Default::default(),
                    focus_handle,
                    action_context: None,
                    selected_index: None,
                    delayed: false,
                    clicked: false,
                    end_slot_action: None,
                    key_context: SharedString::new_static("menu"),
                    _on_blur_subscription,
                    keep_open_on_confirm: true,
                    fixed_width: None,
                    spacing: ListItemSpacing::default(),
                    main_menu: None,
                    main_menu_observed_bounds: Rc::new(Cell::new(None)),
                    documentation_aside: None,
                    aside_trigger_bounds: Rc::new(RefCell::new(HashMap::default())),
                    submenu_state: SubmenuState::Closed,
                    hover_target: HoverTarget::MainMenu,
                    submenu_pointer_origin: None,
                    close_submenu_when_mouse_stops: None,
                    scroll_handle: ScrollHandle::new(),
                    rows_handle: ScrollHandle::new(),
                    submenu_trigger_bounds: Rc::new(Cell::new(None)),
                    submenu_trigger_mouse_down: false,
                    ignore_blur_until: None,
                    suppress_focus_selection: !window.is_a11y_enabled(),
                },
                window,
                cx,
            )
        })
    }

    /// Rebuilds the menu.
    ///
    /// This is used to refresh the menu entries when entries are toggled when the menu is configured with
    /// `keep_open_on_confirm = true`.
    ///
    /// This only works if the [`ContextMenu`] was constructed using [`ContextMenu::build_persistent`]. Otherwise it is
    /// a no-op.
    pub fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(builder) = self.builder.clone() else {
            return;
        };

        // The way we rebuild the menu is a bit of a hack.
        let focus_handle = cx.focus_handle();
        let new_menu = (builder.clone())(
            Self {
                builder: Some(builder),
                items: Default::default(),
                focus_handle: focus_handle.clone(),
                action_context: None,
                selected_index: None,
                delayed: false,
                clicked: false,
                end_slot_action: None,
                key_context: SharedString::new_static("menu"),
                _on_blur_subscription: cx.on_blur(
                    &focus_handle,
                    window,
                    |this: &mut ContextMenu, window, cx| {
                        if let Some(ignore_until) = this.ignore_blur_until {
                            if Instant::now() < ignore_until {
                                return;
                            } else {
                                this.ignore_blur_until = None;
                            }
                        }

                        if this.main_menu.is_none() {
                            if let SubmenuState::Open(open_submenu) = &this.submenu_state {
                                let submenu_focus =
                                    open_submenu.entity.read(cx).focus_handle.clone();
                                if submenu_focus.contains_focused(window, cx) {
                                    return;
                                }
                            }
                        }

                        this.cancel(&menu::Cancel, window, cx)
                    },
                ),
                keep_open_on_confirm: false,
                fixed_width: None,
                spacing: self.spacing,
                main_menu: None,
                main_menu_observed_bounds: Rc::new(Cell::new(None)),
                documentation_aside: None,
                aside_trigger_bounds: Rc::new(RefCell::new(HashMap::default())),
                submenu_state: SubmenuState::Closed,
                hover_target: HoverTarget::MainMenu,
                submenu_pointer_origin: None,
                close_submenu_when_mouse_stops: None,
                scroll_handle: ScrollHandle::new(),
                rows_handle: ScrollHandle::new(),
                submenu_trigger_bounds: Rc::new(Cell::new(None)),
                submenu_trigger_mouse_down: false,
                ignore_blur_until: None,
                suppress_focus_selection: !window.is_a11y_enabled(),
            },
            window,
            cx,
        );

        self.items = new_menu.items;
        self.spacing = new_menu.spacing;

        cx.notify();
    }

    pub fn context(mut self, focus: FocusHandle) -> Self {
        self.action_context = Some(focus);
        self
    }

    pub fn header(mut self, title: impl Into<SharedString>) -> Self {
        self.items.push(ContextMenuItem::Header(title.into()));
        self
    }

    pub fn header_with_link(
        mut self,
        title: impl Into<SharedString>,
        link_label: impl Into<SharedString>,
        link_url: impl Into<SharedString>,
    ) -> Self {
        self.items.push(ContextMenuItem::HeaderWithLink(
            title.into(),
            link_label.into(),
            link_url.into(),
        ));
        self
    }

    pub fn separator(mut self) -> Self {
        self.items.push(ContextMenuItem::Separator);
        self
    }

    pub fn extend<I: Into<ContextMenuItem>>(mut self, items: impl IntoIterator<Item = I>) -> Self {
        self.items.extend(items.into_iter().map(Into::into));
        self
    }

    pub fn item(mut self, item: impl Into<ContextMenuItem>) -> Self {
        self.items.push(item.into());
        self
    }

    pub fn push_item(&mut self, item: impl Into<ContextMenuItem>) {
        self.items.push(item.into());
    }

    pub fn entry(
        mut self,
        label: impl Into<SharedString>,
        action: Option<Box<dyn Action>>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: None,
            label: label.into(),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            secondary_handler: None,
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_position: IconPosition::End,
            icon_size: IconSize::Small,
            icon_color: None,
            action,
            disabled: false,
            documentation_aside: None,
            end_slot_icon: None,
            end_slot_title: None,
            end_slot_handler: None,
            show_end_slot_on_hover: false,
        }));
        self
    }

    pub fn entry_with_end_slot(
        mut self,
        label: impl Into<SharedString>,
        action: Option<Box<dyn Action>>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
        end_slot_icon: IconName,
        end_slot_title: SharedString,
        end_slot_handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: None,
            label: label.into(),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            secondary_handler: None,
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_position: IconPosition::End,
            icon_size: IconSize::Small,
            icon_color: None,
            action,
            disabled: false,
            documentation_aside: None,
            end_slot_icon: Some(end_slot_icon),
            end_slot_title: Some(end_slot_title),
            end_slot_handler: Some(Rc::new(move |_, window, cx| end_slot_handler(window, cx))),
            show_end_slot_on_hover: false,
        }));
        self
    }

    pub fn entry_with_end_slot_on_hover(
        mut self,
        label: impl Into<SharedString>,
        action: Option<Box<dyn Action>>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
        end_slot_icon: IconName,
        end_slot_title: SharedString,
        end_slot_handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: None,
            label: label.into(),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            secondary_handler: None,
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_position: IconPosition::End,
            icon_size: IconSize::Small,
            icon_color: None,
            action,
            disabled: false,
            documentation_aside: None,
            end_slot_icon: Some(end_slot_icon),
            end_slot_title: Some(end_slot_title),
            end_slot_handler: Some(Rc::new(move |_, window, cx| end_slot_handler(window, cx))),
            show_end_slot_on_hover: true,
        }));
        self
    }

    pub fn toggleable_entry(
        self,
        label: impl Into<SharedString>,
        toggled: bool,
        position: IconPosition,
        action: Option<Box<dyn Action>>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.toggleable_entry_disabled_when(label, toggled, false, position, action, handler)
    }

    /// Like [`Self::toggleable_entry`], but the entry is rendered disabled (and its handler is not
    /// invoked) when `disabled` is `true`.
    pub fn toggleable_entry_disabled_when(
        mut self,
        label: impl Into<SharedString>,
        toggled: bool,
        disabled: bool,
        position: IconPosition,
        action: Option<Box<dyn Action>>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: Some((position, toggled)),
            label: label.into(),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            secondary_handler: None,
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_position: position,
            icon_size: IconSize::Small,
            icon_color: None,
            action,
            disabled,
            documentation_aside: None,
            end_slot_icon: None,
            end_slot_title: None,
            end_slot_handler: None,
            show_end_slot_on_hover: false,
        }));
        self
    }

    pub fn custom_row(
        mut self,
        entry_render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::CustomEntry {
            entry_render: Box::new(entry_render),
            handler: Rc::new(|_, _, _| {}),
            selectable: false,
            documentation_aside: None,
        });
        self
    }

    pub fn custom_entry(
        mut self,
        entry_render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::CustomEntry {
            entry_render: Box::new(entry_render),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            selectable: true,
            documentation_aside: None,
        });
        self
    }

    pub fn custom_entry_with_docs(
        mut self,
        entry_render: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        handler: impl Fn(&mut Window, &mut App) + 'static,
        documentation_aside: Option<DocumentationAside>,
    ) -> Self {
        self.items.push(ContextMenuItem::CustomEntry {
            entry_render: Box::new(entry_render),
            handler: Rc::new(move |_, window, cx| handler(window, cx)),
            selectable: true,
            documentation_aside,
        });
        self
    }

    pub fn selectable(mut self, selectable: bool) -> Self {
        if let Some(ContextMenuItem::CustomEntry {
            selectable: entry_selectable,
            ..
        }) = self.items.last_mut()
        {
            *entry_selectable = selectable;
        }
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.items.push(ContextMenuItem::Label(label.into()));
        self
    }

    pub fn action(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.action_checked(label, action, false)
    }

    pub fn action_checked(
        self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        checked: bool,
    ) -> Self {
        self.action_checked_with_disabled(label, action, checked, false)
    }

    pub fn action_checked_with_disabled(
        mut self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        checked: bool,
        disabled: bool,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: if checked {
                Some((IconPosition::Start, true))
            } else {
                None
            },
            label: label.into(),
            action: Some(action.boxed_clone()),
            handler: Rc::new(move |context, window, cx| {
                if let Some(context) = &context {
                    window.focus(context, cx);
                }
                window.dispatch_action(action.boxed_clone(), cx);
            }),
            secondary_handler: None,
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_position: IconPosition::End,
            icon_size: IconSize::Small,
            icon_color: None,
            disabled,
            documentation_aside: None,
            end_slot_icon: None,
            end_slot_title: None,
            end_slot_handler: None,
            show_end_slot_on_hover: false,
        }));
        self
    }

    pub fn action_disabled_when(
        mut self,
        disabled: bool,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: None,
            label: label.into(),
            action: Some(action.boxed_clone()),
            handler: Rc::new(move |context, window, cx| {
                if let Some(context) = &context {
                    window.focus(context, cx);
                }
                window.dispatch_action(action.boxed_clone(), cx);
            }),
            secondary_handler: None,
            icon: None,
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_size: IconSize::Small,
            icon_position: IconPosition::End,
            icon_color: None,
            disabled,
            documentation_aside: None,
            end_slot_icon: None,
            end_slot_title: None,
            end_slot_handler: None,
            show_end_slot_on_hover: false,
        }));
        self
    }

    pub fn link(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.link_with_handler(label, action, |_, _| {})
    }

    pub fn link_with_handler(
        mut self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Entry(ContextMenuEntry {
            toggle: None,
            label: label.into(),
            action: Some(action.boxed_clone()),
            handler: Rc::new(move |_, window, cx| {
                handler(window, cx);
                window.dispatch_action(action.boxed_clone(), cx);
            }),
            secondary_handler: None,
            icon: Some(IconName::ArrowUpRight),
            custom_icon_path: None,
            custom_icon_svg: None,
            icon_size: IconSize::XSmall,
            icon_position: IconPosition::End,
            icon_color: None,
            disabled: false,
            documentation_aside: None,
            end_slot_icon: None,
            end_slot_title: None,
            end_slot_handler: None,
            show_end_slot_on_hover: false,
        }));
        self
    }

    pub fn submenu(
        mut self,
        label: impl Into<SharedString>,
        builder: impl Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Submenu {
            label: label.into(),
            icon: None,
            icon_color: None,
            builder: Rc::new(builder),
        });
        self
    }

    pub fn submenu_with_icon(
        mut self,
        label: impl Into<SharedString>,
        icon: IconName,
        builder: impl Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Submenu {
            label: label.into(),
            icon: Some(icon),
            icon_color: None,
            builder: Rc::new(builder),
        });
        self
    }

    pub fn submenu_with_colored_icon(
        mut self,
        label: impl Into<SharedString>,
        icon: IconName,
        icon_color: Color,
        builder: impl Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu + 'static,
    ) -> Self {
        self.items.push(ContextMenuItem::Submenu {
            label: label.into(),
            icon: Some(icon),
            icon_color: Some(icon_color),
            builder: Rc::new(builder),
        });
        self
    }

    pub fn keep_open_on_confirm(mut self, keep_open: bool) -> Self {
        self.keep_open_on_confirm = keep_open;
        self
    }

    pub fn trigger_end_slot_handler(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_index.and_then(|ix| self.items.get(ix)) else {
            return;
        };
        let ContextMenuItem::Entry(entry) = entry else {
            return;
        };
        let Some(handler) = entry.end_slot_handler.as_ref() else {
            return;
        };
        handler(None, window, cx);
    }

    pub fn fixed_width(mut self, width: DefiniteLength) -> Self {
        self.fixed_width = Some(width);
        self
    }

    pub fn spacing(mut self, spacing: ListItemSpacing) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn end_slot_action(mut self, action: Box<dyn Action>) -> Self {
        self.end_slot_action = Some(action);
        self
    }

    pub fn key_context(mut self, context: impl Into<SharedString>) -> Self {
        self.key_context = context.into();
        self
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    pub fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected_index else {
            return cx.emit(DismissEvent);
        };

        if let Some(ContextMenuItem::Submenu { builder, .. }) = self.items.get(ix) {
            self.open_submenu(
                ix,
                builder.clone(),
                SubmenuOpenTrigger::Keyboard,
                window,
                cx,
            );

            if let SubmenuState::Open(open_submenu) = &self.submenu_state {
                let focus_handle = open_submenu.entity.read(cx).focus_handle.clone();
                window.focus(&focus_handle, cx);
                open_submenu.entity.update(cx, |submenu, cx| {
                    submenu.select_first(&SelectFirst, window, cx);
                });
            }

            cx.notify();
            return;
        }

        let context = self.action_context.as_ref();

        if let Some(
            ContextMenuItem::Entry(ContextMenuEntry {
                handler,
                disabled: false,
                ..
            })
            | ContextMenuItem::CustomEntry { handler, .. },
        ) = self.items.get(ix)
        {
            (handler)(context, window, cx)
        }

        if self.main_menu.is_some() && !self.keep_open_on_confirm {
            self.clicked = true;
        }

        if self.keep_open_on_confirm {
            self.rebuild(window, cx);
        } else {
            cx.emit(DismissEvent);
        }
    }

    pub fn secondary_confirm(
        &mut self,
        _: &menu::SecondaryConfirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.selected_index else {
            return;
        };

        if let Some(ContextMenuItem::Submenu { builder, .. }) = self.items.get(ix) {
            self.open_submenu(
                ix,
                builder.clone(),
                SubmenuOpenTrigger::Keyboard,
                window,
                cx,
            );

            if let SubmenuState::Open(open_submenu) = &self.submenu_state {
                let focus_handle = open_submenu.entity.read(cx).focus_handle.clone();
                window.focus(&focus_handle, cx);
                open_submenu.entity.update(cx, |submenu, cx| {
                    submenu.select_first(&SelectFirst, window, cx);
                });
            }

            cx.notify();
            return;
        }

        let context = self.action_context.as_ref();

        if let Some(ContextMenuItem::Entry(ContextMenuEntry {
            handler,
            secondary_handler,
            disabled: false,
            ..
        })) = self.items.get(ix)
        {
            if let Some(secondary) = secondary_handler {
                (secondary)(context, window, cx)
            } else {
                (handler)(context, window, cx)
            }
        } else if let Some(ContextMenuItem::CustomEntry { handler, .. }) = self.items.get(ix) {
            (handler)(context, window, cx)
        }

        if self.main_menu.is_some() && !self.keep_open_on_confirm {
            self.clicked = true;
        }

        if self.keep_open_on_confirm {
            self.rebuild(window, cx);
        } else {
            cx.emit(DismissEvent);
        }
    }

    pub fn cancel(&mut self, _: &menu::Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.main_menu.is_some() {
            cx.emit(DismissEvent);

            // Restore keyboard focus to the parent menu so arrow keys / Escape / Enter work again.
            if let Some(parent) = &self.main_menu {
                let parent_focus = parent.read(cx).focus_handle.clone();

                parent.update(cx, |parent, _cx| {
                    parent.ignore_blur_until = Some(Instant::now() + Duration::from_millis(200));
                });

                window.focus(&parent_focus, cx);
            }

            return;
        }

        cx.emit(DismissEvent);
    }

    pub fn end_slot(&mut self, _: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.selected_index.and_then(|ix| self.items.get(ix)) else {
            return;
        };
        let ContextMenuItem::Entry(entry) = item else {
            return;
        };
        let Some(handler) = entry.end_slot_handler.as_ref() else {
            return;
        };
        handler(None, window, cx);
        self.rebuild(window, cx);
        cx.notify();
    }

    pub fn clear_selected(&mut self) {
        self.selected_index = None;
    }

    pub fn select_first(&mut self, _: &SelectFirst, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.items.iter().position(|item| item.is_selectable()) {
            self.select_index(ix, window, cx);
        }
        cx.notify();
    }

    /// Selects the currently-checked entry if one exists (e.g. the active value
    /// in a single-select dropdown), otherwise the first selectable item.
    ///
    /// This is intended to be called when the menu opens. Per the ARIA menu
    /// button pattern, opening a menu should place focus on a menu item rather
    /// than the menu container, so that assistive technology immediately
    /// announces a meaningful item (ideally the current selection) instead of
    /// just "menu".
    pub fn select_toggled_or_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let toggled_ix = self.items.iter().position(|item| {
            matches!(
                item,
                ContextMenuItem::Entry(ContextMenuEntry {
                    toggle: Some((_, true)),
                    ..
                })
            )
        });
        if let Some(ix) = toggled_ix {
            self.select_index(ix, window, cx);
            cx.notify();
        } else {
            self.select_first(&SelectFirst, window, cx);
        }
    }

    pub fn select_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        for (ix, item) in self.items.iter().enumerate().rev() {
            if item.is_selectable() {
                return self.select_index(ix, window, cx);
            }
        }
        None
    }

    fn handle_select_last(&mut self, _: &SelectLast, window: &mut Window, cx: &mut Context<Self>) {
        if self.select_last(window, cx).is_some() {
            cx.notify();
        }
    }

    pub fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected_index {
            let next_index = ix + 1;
            if self.items.len() <= next_index {
                self.select_first(&SelectFirst, window, cx);
                return;
            } else {
                for (ix, item) in self.items.iter().enumerate().skip(next_index) {
                    if item.is_selectable() {
                        self.select_index(ix, window, cx);
                        cx.notify();
                        return;
                    }
                }
            }
        }
        self.select_first(&SelectFirst, window, cx);
    }

    pub fn select_previous(
        &mut self,
        _: &SelectPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.selected_index {
            for (ix, item) in self.items.iter().enumerate().take(ix).rev() {
                if item.is_selectable() {
                    self.select_index(ix, window, cx);
                    cx.notify();
                    return;
                }
            }
        }
        self.handle_select_last(&SelectLast, window, cx);
    }

    pub fn select_submenu_child(
        &mut self,
        _: &SelectChild,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.selected_index else {
            return;
        };

        let Some(ContextMenuItem::Submenu { builder, .. }) = self.items.get(ix) else {
            return;
        };

        self.open_submenu(
            ix,
            builder.clone(),
            SubmenuOpenTrigger::Keyboard,
            window,
            cx,
        );

        if let SubmenuState::Open(open_submenu) = &self.submenu_state {
            let focus_handle = open_submenu.entity.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            open_submenu.entity.update(cx, |submenu, cx| {
                submenu.select_first(&SelectFirst, window, cx);
            });
        }

        cx.notify();
    }

    pub fn select_submenu_parent(
        &mut self,
        _: &SelectParent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.main_menu.is_none() {
            return;
        }

        if let Some(parent) = &self.main_menu {
            let parent_clone = parent.clone();

            let parent_focus = parent.read(cx).focus_handle.clone();
            window.focus(&parent_focus, cx);

            cx.emit(DismissEvent);

            parent_clone.update(cx, |parent, cx| {
                if let SubmenuState::Open(open_submenu) = &parent.submenu_state {
                    let trigger_index = open_submenu.item_index;
                    parent.close_submenu(false, cx);
                    let _ = parent.select_index(trigger_index, window, cx);
                    cx.notify();
                }
            });

            return;
        }

        cx.emit(DismissEvent);
    }

    fn select_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.documentation_aside = None;
        let item = self.items.get(ix)?;
        if item.is_selectable() {
            self.selected_index = Some(ix);
            match item {
                ContextMenuItem::Entry(entry) => {
                    if let Some(callback) = &entry.documentation_aside {
                        self.documentation_aside = Some((ix, callback.clone()));
                    }
                }
                ContextMenuItem::CustomEntry {
                    documentation_aside: Some(callback),
                    ..
                } => {
                    self.documentation_aside = Some((ix, callback.clone()));
                }
                ContextMenuItem::Submenu { .. } => {}
                _ => (),
            }
            self.scroll_to_row(ix);
        }
        Some(ix)
    }

    fn create_submenu(
        builder: Rc<dyn Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu>,
        parent_entity: Entity<ContextMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<ContextMenu>, Subscription) {
        let submenu = Self::build_submenu(builder, parent_entity, window, cx);

        let dismiss_subscription = cx.subscribe(&submenu, |this, submenu, _: &DismissEvent, cx| {
            let should_dismiss_parent = submenu.read(cx).clicked;

            this.close_submenu(false, cx);

            if should_dismiss_parent {
                cx.emit(DismissEvent);
            }
        });

        (submenu, dismiss_subscription)
    }

    fn build_submenu(
        builder: Rc<dyn Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu>,
        parent_entity: Entity<ContextMenu>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<ContextMenu> {
        cx.new(|cx| {
            let focus_handle = cx.focus_handle();

            let _on_blur_subscription = cx.on_blur(
                &focus_handle,
                window,
                |_this: &mut ContextMenu, _window, _cx| {},
            );

            let mut menu = ContextMenu {
                builder: None,
                items: Default::default(),
                focus_handle,
                action_context: None,
                selected_index: None,
                delayed: false,
                clicked: false,
                end_slot_action: None,
                key_context: SharedString::new_static("menu"),
                _on_blur_subscription,
                keep_open_on_confirm: false,
                fixed_width: None,
                spacing: ListItemSpacing::default(),
                documentation_aside: None,
                aside_trigger_bounds: Rc::new(RefCell::new(HashMap::default())),
                main_menu: Some(parent_entity),
                main_menu_observed_bounds: Rc::new(Cell::new(None)),
                submenu_state: SubmenuState::Closed,
                hover_target: HoverTarget::MainMenu,
                submenu_pointer_origin: None,
                close_submenu_when_mouse_stops: None,
                scroll_handle: ScrollHandle::new(),
                rows_handle: ScrollHandle::new(),
                submenu_trigger_bounds: Rc::new(Cell::new(None)),
                submenu_trigger_mouse_down: false,
                ignore_blur_until: None,
                suppress_focus_selection: !window.is_a11y_enabled(),
            };

            menu = (builder)(menu, window, cx);
            menu
        })
    }

    fn close_submenu(&mut self, clear_selection: bool, cx: &mut Context<Self>) {
        self.submenu_state = SubmenuState::Closed;
        self.hover_target = HoverTarget::MainMenu;
        self.submenu_pointer_origin = None;
        self.close_submenu_when_mouse_stops = None;
        self.main_menu_observed_bounds.set(None);
        self.submenu_trigger_bounds.set(None);

        if clear_selection {
            self.selected_index = None;
        }

        cx.notify();
    }

    fn open_submenu(
        &mut self,
        item_index: usize,
        builder: Rc<dyn Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu>,
        reason: SubmenuOpenTrigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // If the submenu is already open for this item, don't recreate it.
        if matches!(
            &self.submenu_state,
            SubmenuState::Open(open_submenu) if open_submenu.item_index == item_index
        ) {
            return;
        }

        let (submenu, dismiss_subscription) =
            Self::create_submenu(builder, cx.entity(), window, cx);

        let flip_left = self
            .main_menu_observed_bounds
            .get()
            .is_some_and(|bounds| bounds.right() + px(200.0) > window.viewport_size().width);

        // If we're switching from one submenu item to another, throw away any previously-captured
        // offset so we don't reuse a stale position.
        self.main_menu_observed_bounds.set(None);
        self.submenu_trigger_bounds.set(None);

        self.submenu_pointer_origin =
            matches!(reason, SubmenuOpenTrigger::Pointer).then(|| window.mouse_position());
        self.close_submenu_when_mouse_stops = None;
        self.hover_target = HoverTarget::MainMenu;

        // When opening a submenu via keyboard, there is a brief moment where focus/hover can
        // transition in a way that triggers the parent menu's `on_blur` dismissal.
        if matches!(reason, SubmenuOpenTrigger::Keyboard) {
            self.ignore_blur_until = Some(Instant::now() + Duration::from_millis(150));
        }

        let trigger_bounds = self.submenu_trigger_bounds.get();

        self.submenu_state = SubmenuState::Open(OpenSubmenu {
            item_index,
            entity: submenu,
            trigger_bounds,
            offset: None,
            flip_left,
            _dismiss_subscription: dismiss_subscription,
        });

        cx.notify();
    }

    pub fn on_action_dispatch(
        &mut self,
        dispatched: &dyn Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.clicked {
            cx.propagate();
            return;
        }

        if let Some(ix) = self.items.iter().position(|item| {
            if let ContextMenuItem::Entry(ContextMenuEntry {
                action: Some(action),
                disabled: false,
                ..
            }) = item
            {
                action.partial_eq(dispatched)
            } else {
                false
            }
        }) {
            self.select_index(ix, window, cx);
            self.delayed = true;
            cx.notify();
            let action = dispatched.boxed_clone();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                cx.update(|window, cx| {
                    this.update(cx, |this, cx| {
                        this.cancel(&menu::Cancel, window, cx);
                        window.dispatch_action(action, cx);
                    })
                })
            })
            .detach_and_log_err(cx);
        } else {
            cx.propagate()
        }
    }

    pub fn on_blur_subscription(mut self, new_subscription: Subscription) -> Self {
        self._on_blur_subscription = new_subscription;
        self
    }

    fn render_menu_item(
        &self,
        ix: usize,
        item: &ContextMenuItem,
        reserve_icon_column: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // The menu keeps real focus on its container, so for assistive
        // technology to track the selected item we report it as the active
        // descendant. GPUI only honors this while the menu actually holds
        // focus, so we mark the selected item unconditionally here.
        let is_active_descendant = |selectable: bool| selectable && Some(ix) == self.selected_index;
        match item {
            ContextMenuItem::Separator => menu_separator(cx),
            ContextMenuItem::Header(header) => {
                menu_header(header.clone(), None, reserve_icon_column)
            }
            ContextMenuItem::HeaderWithLink(header, label, url) => {
                let url = url.clone();
                let link_id = ElementId::Name(format!("link-{}", url).into());
                menu_header(
                    header.clone(),
                    Some(
                        Button::new(link_id, label.clone())
                            .color(Color::Muted)
                            .label_size(LabelSize::Small)
                            .size(ButtonSize::None)
                            .style(ButtonStyle::Transparent)
                            .on_click(move |_, _, cx| {
                                let url = url.clone();
                                cx.open_url(&url);
                            })
                            .into_any_element(),
                    ),
                    reserve_icon_column,
                )
            }
            ContextMenuItem::Label(label) => ListItem::new(ix)
                .inset(true)
                .popup_row_style(PopupRowStyle::Menu)
                .spacing(self.spacing)
                .disabled(true)
                .child(menu_row_content(reserve_icon_column, None).child(Label::new(label.clone())))
                .into_any_element(),
            ContextMenuItem::Entry(entry) => self
                .render_menu_entry(
                    ix,
                    entry,
                    reserve_icon_column,
                    is_active_descendant(true),
                    window,
                    cx,
                )
                .into_any_element(),
            ContextMenuItem::CustomEntry {
                entry_render,
                handler,
                selectable,
                documentation_aside,
                ..
            } => {
                let handler = handler.clone();
                let menu = cx.entity().downgrade();
                let selectable = *selectable;
                let aside_trigger_bounds = self.aside_trigger_bounds.clone();

                div()
                    .id(("context-menu-child", ix))
                    .when_some(documentation_aside.clone(), |this, documentation_aside| {
                        this.occlude()
                            .on_hover(cx.listener(move |menu, hovered, _, cx| {
                            if *hovered {
                                menu.documentation_aside = Some((ix, documentation_aside.clone()));
                            } else if matches!(menu.documentation_aside, Some((id, _)) if id == ix)
                            {
                                menu.documentation_aside = None;
                            }
                            cx.notify();
                        }))
                    })
                    .when(documentation_aside.is_some(), |this| {
                        this.child(
                            canvas(
                                {
                                    let aside_trigger_bounds = aside_trigger_bounds.clone();
                                    move |bounds, _window, _cx| {
                                        aside_trigger_bounds.borrow_mut().insert(ix, bounds);
                                    }
                                },
                                |_bounds, _state, _window, _cx| {},
                            )
                            .size_full()
                            .absolute()
                            .top_0()
                            .left_0(),
                        )
                    })
                    .child(
                        ListItem::new(ix)
                            .inset(true)
                            .popup_row_style(PopupRowStyle::Menu)
                            .spacing(self.spacing)
                            .when(selectable, |item| item.aria_role(Role::MenuItem))
                            .when(is_active_descendant(selectable), |item| {
                                item.aria_active_descendant()
                            })
                            .toggle_state(Some(ix) == self.selected_index)
                            .selectable(selectable)
                            .when(selectable, |item| {
                                item.on_click({
                                    let context = self.action_context.clone();
                                    let keep_open_on_confirm = self.keep_open_on_confirm;
                                    move |_, window, cx| {
                                        handler(context.as_ref(), window, cx);
                                        menu.update(cx, |menu, cx| {
                                            menu.clicked = true;

                                            if keep_open_on_confirm {
                                                menu.rebuild(window, cx);
                                            } else {
                                                cx.emit(DismissEvent);
                                            }
                                        })
                                        .ok();
                                    }
                                })
                            })
                            .child(entry_render(window, cx)),
                    )
                    .into_any_element()
            }
            ContextMenuItem::Submenu {
                label,
                icon,
                icon_color,
                ..
            } => self
                .render_submenu_item_trigger(
                    ix,
                    label.clone(),
                    *icon,
                    *icon_color,
                    reserve_icon_column,
                    is_active_descendant(true),
                    cx,
                )
                .into_any_element(),
        }
    }

    fn render_submenu_item_trigger(
        &self,
        ix: usize,
        label: SharedString,
        icon: Option<IconName>,
        icon_color: Option<Color>,
        reserve_icon_column: bool,
        is_active_descendant: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let toggle_state = Some(ix) == self.selected_index
            || matches!(
                &self.submenu_state,
                SubmenuState::Open(open_submenu) if open_submenu.item_index == ix
            );

        div()
            .id(("context-menu-submenu-trigger", ix))
            .debug_selector(|| format!("MENU_ITEM-{}", label))
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, _, _| {
                // This prevents on_hover(false) from closing the submenu during a click.
                if event.button == MouseButton::Left {
                    this.submenu_trigger_mouse_down = true;
                }
            }))
            .capture_any_mouse_up(cx.listener(move |this, event: &MouseUpEvent, _, _| {
                if event.button == MouseButton::Left {
                    this.submenu_trigger_mouse_down = false;
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if matches!(&this.submenu_state, SubmenuState::Open(_))
                    || this.selected_index == Some(ix)
                {
                    this.submenu_pointer_origin = Some(event.position);
                }

                cx.notify();
            }))
            .child(
                ListItem::new(ix)
                    .inset(true)
                    .popup_row_style(PopupRowStyle::Menu)
                    .spacing(self.spacing)
                    .aria_role(Role::MenuItem)
                    .when(is_active_descendant, |item| item.aria_active_descendant())
                    .aria_label(label.clone())
                    .toggle_state(toggle_state)
                    .child(
                        canvas(
                            {
                                let trigger_bounds_cell = self.submenu_trigger_bounds.clone();
                                move |bounds, _window, _cx| {
                                    if toggle_state {
                                        trigger_bounds_cell.set(Some(bounds));
                                    }
                                }
                            },
                            |_bounds, _state, _window, _cx| {},
                        )
                        .size_full()
                        .absolute()
                        .top_0()
                        .left_0(),
                    )
                    .on_hover(cx.listener(move |this, hovered, window, cx| {
                        let mouse_pos = window.mouse_position();

                        if *hovered {
                            this.clear_selected();
                            this.suppress_focus_selection = true;
                            window.focus(&this.focus_handle.clone(), cx);
                            this.hover_target = HoverTarget::MainMenu;

                            if let Some(ContextMenuItem::Submenu { builder, .. }) =
                                this.items.get(ix)
                            {
                                this.open_submenu(
                                    ix,
                                    builder.clone(),
                                    SubmenuOpenTrigger::Pointer,
                                    window,
                                    cx,
                                );
                            }

                            cx.notify();
                        } else {
                            // A key press ends the hover of a mouse that still rests here.
                            if this.submenu_trigger_mouse_down || window.last_input_was_keyboard() {
                                return;
                            }

                            let is_open_for_this_item = matches!(
                                &this.submenu_state,
                                SubmenuState::Open(open_submenu) if open_submenu.item_index == ix
                            );

                            let mouse_in_submenu_zone = this
                                .padded_submenu_bounds()
                                .is_some_and(|bounds| bounds.contains(&window.mouse_position()));

                            if is_open_for_this_item
                                && this.hover_target != HoverTarget::Submenu
                                && !mouse_in_submenu_zone
                                && !this.is_on_the_way_to_submenu(mouse_pos)
                            {
                                this.close_submenu(false, cx);
                                this.clear_selected();
                                this.suppress_focus_selection = true;
                                window.focus(&this.focus_handle.clone(), cx);
                                cx.notify();
                            }
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if matches!(
                            &this.submenu_state,
                            SubmenuState::Open(open_submenu) if open_submenu.item_index == ix
                        ) {
                            return;
                        }

                        if let Some(ContextMenuItem::Submenu { builder, .. }) = this.items.get(ix) {
                            this.open_submenu(
                                ix,
                                builder.clone(),
                                SubmenuOpenTrigger::Pointer,
                                window,
                                cx,
                            );
                        }
                    }))
                    .child(
                        menu_row_content(
                            reserve_icon_column,
                            icon.map(|icon_name| {
                                Icon::new(icon_name)
                                    .size(IconSize::Small)
                                    .color(icon_color.unwrap_or(Color::Muted))
                                    .into_any_element()
                            }),
                        )
                        .child(
                            h_flex()
                                .flex_1()
                                .gap_2()
                                .justify_between()
                                .child(Label::new(label).color(Color::Default))
                                .child(
                                    Icon::new(IconName::ChevronRight)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                ),
                        ),
                    ),
            )
    }

    /// Whether the mouse is between the row that opened the submenu and the submenu itself, so
    /// that the other rows it crosses are not what the user is after.
    fn is_on_the_way_to_submenu(&self, mouse_position: Point<Pixels>) -> bool {
        const TOLERANCE: Pixels = px(10.);
        let SubmenuState::Open(open_submenu) = &self.submenu_state else {
            return false;
        };
        // Until the submenu is laid out, these are the bounds of the menu that opens it.
        if open_submenu.offset.is_none() {
            return false;
        }
        let Some((origin, submenu)) = self
            .submenu_pointer_origin
            .zip(self.main_menu_observed_bounds.get())
        else {
            return false;
        };
        let near_edge = if submenu.center().x < origin.x {
            submenu.right()
        } else {
            submenu.left()
        };
        let distance = near_edge - origin.x;
        if distance == px(0.) {
            return false;
        }
        let progress = (mouse_position.x - origin.x) / distance;
        if progress <= 0. {
            return false;
        }
        let progress = progress.min(1.);
        let top = origin.y + (submenu.top() - origin.y) * progress - TOLERANCE * progress;
        let bottom = origin.y + (submenu.bottom() - origin.y) * progress + TOLERANCE * progress;
        mouse_position.y >= top && mouse_position.y <= bottom
    }

    /// Whether the mouse went from the submenu back over the row that opened it, and not just past
    /// one of the submenu's other sides.
    fn has_left_submenu(&self, mouse_position: Point<Pixels>) -> bool {
        const TOLERANCE: Pixels = px(100.);
        let submenu = self.main_menu_observed_bounds.get();
        if submenu.is_some_and(|submenu| submenu.contains(&mouse_position)) {
            return false;
        }
        let Some((origin, submenu)) = self.submenu_pointer_origin.zip(submenu) else {
            return true;
        };
        if submenu.center().x < origin.x {
            mouse_position.x > origin.x + TOLERANCE
        } else {
            mouse_position.x < origin.x - TOLERANCE
        }
    }

    fn close_submenu_when_mouse_stops(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_submenu_when_mouse_stops = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.hover_target == HoverTarget::MainMenu && !window.last_input_was_keyboard() {
                    this.close_submenu(false, cx);
                    window.focus(&this.focus_handle.clone(), cx);
                }
            })
            .ok();
        }));
    }

    fn scroll_to_row(&self, ix: usize) {
        let Some((first, row)) = self
            .rows_handle
            .bounds_for_item(0)
            .zip(self.rows_handle.bounds_for_item(ix))
        else {
            return;
        };
        let padding = POPUP_MENU_METRICS.vertical_padding;
        let top = row.top() - first.top();
        let bottom = row.bottom() - first.top() + padding * 2.;
        let viewport_height = self.scroll_handle.bounds().size.height;
        let mut offset = self.scroll_handle.offset();
        if top + offset.y < px(0.) {
            offset.y = -top;
        } else if bottom + offset.y > viewport_height {
            offset.y = viewport_height - bottom;
        }
        self.scroll_handle.set_offset(offset);
    }

    fn padded_submenu_bounds(&self) -> Option<Bounds<Pixels>> {
        let bounds = self.main_menu_observed_bounds.get()?;
        Some(Bounds {
            origin: Point {
                x: bounds.origin.x - px(50.0),
                y: bounds.origin.y - px(50.0),
            },
            size: Size {
                width: bounds.size.width + px(100.0),
                height: bounds.size.height + px(100.0),
            },
        })
    }

    fn render_submenu_container(
        &self,
        ix: usize,
        submenu: Entity<ContextMenu>,
        offset: Pixels,
        flip_left: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bounds_cell = self.main_menu_observed_bounds.clone();
        let canvas = canvas(
            {
                move |bounds, _window, _cx| {
                    bounds_cell.set(Some(bounds));
                }
            },
            |_bounds, _state, _window, _cx| {},
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();

        div()
            .id(("submenu-container", ix))
            .absolute()
            .top(offset)
            .when(flip_left, |this| this.right_full().mr_neg_0p5())
            .when(!flip_left, |this| this.left_full().ml_neg_0p5())
            .on_hover(cx.listener(|this, hovered, _, _| {
                if *hovered {
                    this.hover_target = HoverTarget::Submenu;
                }
            }))
            .child(
                anchored()
                    .anchor(if flip_left {
                        Anchor::TopRight
                    } else {
                        Anchor::TopLeft
                    })
                    .snap_to_window_with_margin(px(8.0))
                    .child(
                        div()
                            .id(("submenu-hover-zone", ix))
                            .occlude()
                            .child(canvas)
                            .child(submenu),
                    ),
            )
    }

    fn render_menu_entry(
        &self,
        ix: usize,
        entry: &ContextMenuEntry,
        reserve_icon_column: bool,
        is_active_descendant: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ContextMenuEntry {
            toggle,
            label,
            handler,
            icon,
            custom_icon_path,
            custom_icon_svg,
            icon_position,
            icon_size,
            icon_color,
            action,
            disabled,
            documentation_aside,
            end_slot_icon,
            end_slot_title,
            end_slot_handler,
            show_end_slot_on_hover,
            secondary_handler: _,
        } = entry;
        let this = cx.weak_entity();
        // Report the item's keyboard shortcut to assistive technology, resolving
        // the action's binding the same way the visible accelerator (rendered
        // below) is.
        let keyboard_shortcut = action.as_ref().and_then(|action| {
            let binding = self
                .action_context
                .as_ref()
                .map(|focus| KeyBinding::for_action_in(&**action, focus, cx))
                .unwrap_or_else(|| KeyBinding::for_action(&**action, cx));
            binding.keyboard_shortcut_text(window, cx)
        });

        let handler = handler.clone();
        let menu = cx.entity().downgrade();

        let icon_color = if *disabled {
            Color::Muted
        } else if toggle.is_some() {
            icon_color.unwrap_or(Color::Muted)
        } else {
            icon_color.unwrap_or(Color::Default)
        };

        let label_color = if *disabled {
            Color::Disabled
        } else {
            Color::Default
        };

        let decoration_icon = || {
            let decoration = if let Some(custom_path) = custom_icon_path {
                Some(Icon::from_path(custom_path.clone()))
            } else if let Some(custom_icon_svg) = custom_icon_svg {
                Some(Icon::from_external_svg(custom_icon_svg.clone()))
            } else {
                icon.map(Icon::new)
            };
            decoration.map(|decoration| decoration.size(*icon_size).color(icon_color))
        };

        let start_column_icon = match *toggle {
            Some((IconPosition::Start, toggled)) => Some(
                div()
                    .flex_none()
                    .child(
                        Icon::new(icon.unwrap_or(IconName::Check))
                            .color(icon_color)
                            .size(*icon_size),
                    )
                    .when(!toggled, |contents| contents.invisible())
                    .into_any_element(),
            ),
            Some((IconPosition::End, _)) => None,
            None if *icon_position == IconPosition::Start => {
                decoration_icon().map(IntoElement::into_any_element)
            }
            None => None,
        };
        let end_icon = if *icon_position == IconPosition::End {
            decoration_icon()
        } else {
            None
        };

        let label_text = Label::new(label.clone()).color(label_color).truncate();
        let label_element = match end_icon {
            Some(end_icon) => h_flex()
                .gap_1p5()
                .child(label_text)
                .child(end_icon)
                .into_any_element(),
            None => label_text.into_any_element(),
        };

        let aside_trigger_bounds = self.aside_trigger_bounds.clone();

        div()
            .id(("context-menu-child", ix))
            .when_some(documentation_aside.clone(), |this, documentation_aside| {
                this.occlude()
                    .on_hover(cx.listener(move |menu, hovered, _, cx| {
                        if *hovered {
                            menu.documentation_aside = Some((ix, documentation_aside.clone()));
                        } else if matches!(menu.documentation_aside, Some((id, _)) if id == ix) {
                            menu.documentation_aside = None;
                        }
                        cx.notify();
                    }))
            })
            .when(documentation_aside.is_some(), |this| {
                this.child(
                    canvas(
                        {
                            let aside_trigger_bounds = aside_trigger_bounds.clone();
                            move |bounds, _window, _cx| {
                                aside_trigger_bounds.borrow_mut().insert(ix, bounds);
                            }
                        },
                        |_bounds, _state, _window, _cx| {},
                    )
                    .size_full()
                    .absolute()
                    .top_0()
                    .left_0(),
                )
            })
            .child(
                ListItem::new(ix)
                    .group_name("label_container")
                    .inset(true)
                    .popup_row_style(PopupRowStyle::Menu)
                    .spacing(self.spacing)
                    .disabled(*disabled)
                    .aria_role(if toggle.is_some() {
                        Role::MenuItemCheckBox
                    } else {
                        Role::MenuItem
                    })
                    .when_some(*toggle, |item, (_, checked)| item.aria_checked(checked))
                    .when(is_active_descendant, |item| item.aria_active_descendant())
                    .aria_label(label.clone())
                    .when_some(keyboard_shortcut, |item, keyboard_shortcut| {
                        item.aria_keyshortcuts(keyboard_shortcut)
                    })
                    .toggle_state(Some(ix) == self.selected_index)
                    .when(self.main_menu.is_none() && !*disabled, |item| {
                        item.on_hover(cx.listener(move |this, hovered, window, cx| {
                            if *hovered {
                                this.clear_selected();
                                this.suppress_focus_selection = true;
                                window.focus(&this.focus_handle.clone(), cx);

                                if let SubmenuState::Open(open_submenu) = &this.submenu_state {
                                    if open_submenu.item_index != ix {
                                        if this.is_on_the_way_to_submenu(window.mouse_position()) {
                                            this.close_submenu_when_mouse_stops(window, cx);
                                        } else {
                                            this.close_submenu(false, cx);
                                        }
                                        cx.notify();
                                    }
                                }
                            }
                        }))
                    })
                    .when(self.main_menu.is_some(), |item| {
                        item.on_click(cx.listener(move |this, _, window, cx| {
                            if matches!(
                                &this.submenu_state,
                                SubmenuState::Open(open_submenu) if open_submenu.item_index == ix
                            ) {
                                return;
                            }

                            if let Some(ContextMenuItem::Submenu { builder, .. }) =
                                this.items.get(ix)
                            {
                                this.open_submenu(
                                    ix,
                                    builder.clone(),
                                    SubmenuOpenTrigger::Pointer,
                                    window,
                                    cx,
                                );
                            }
                        }))
                        .on_hover(cx.listener(
                            move |this, hovered, window, cx| {
                                if *hovered {
                                    this.clear_selected();
                                    cx.notify();
                                }

                                if let Some(parent) = &this.main_menu {
                                    let mouse_pos = window.mouse_position();
                                    let parent_clone = parent.clone();

                                    if *hovered {
                                        parent.update(cx, |parent, _| {
                                            parent.clear_selected();
                                            parent.hover_target = HoverTarget::Submenu;
                                        });
                                    } else if !window.last_input_was_keyboard() {
                                        parent_clone.update(cx, |parent, cx| {
                                            if matches!(
                                                &parent.submenu_state,
                                                SubmenuState::Open(_)
                                            ) {
                                                if parent.has_left_submenu(mouse_pos) {
                                                    parent.close_submenu(true, cx);
                                                }
                                            }
                                        });
                                    }
                                }
                            },
                        ))
                    })
                    .when_some(*toggle, |list_item, (position, toggled)| match position {
                        IconPosition::Start => list_item,
                        IconPosition::End => list_item.end_slot(
                            div()
                                .flex_none()
                                .child(
                                    Icon::new(icon.unwrap_or(IconName::Check))
                                        .color(icon_color)
                                        .size(*icon_size),
                                )
                                .when(!toggled, |contents| contents.invisible()),
                        ),
                    })
                    .child(
                        menu_row_content(reserve_icon_column, start_column_icon).child(
                            h_flex()
                                .flex_1()
                                .justify_between()
                                .child(label_element)
                                .debug_selector(|| format!("MENU_ITEM-{}", label))
                                .children(action.as_ref().map(|action| {
                                    let binding = self
                                        .action_context
                                        .as_ref()
                                        .map(|focus| {
                                            KeyBinding::for_action_in(&**action, focus, cx)
                                        })
                                        .unwrap_or_else(|| KeyBinding::for_action(&**action, cx));

                                    div()
                                        .ml_4()
                                        .child(
                                            binding.color(Color::Placeholder).disabled(*disabled),
                                        )
                                        .when(
                                            *disabled && documentation_aside.is_some(),
                                            |parent| parent.invisible(),
                                        )
                                }))
                                .when(*disabled && documentation_aside.is_some(), |parent| {
                                    parent.child(
                                        Icon::new(IconName::Info)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                }),
                        ),
                    )
                    .when_some(
                        end_slot_icon
                            .as_ref()
                            .zip(self.end_slot_action.as_ref())
                            .zip(end_slot_title.as_ref())
                            .zip(end_slot_handler.as_ref()),
                        |el, (((icon, action), title), handler)| {
                            el.end_slot({
                                let icon_button = IconButton::new("end-slot-icon", *icon)
                                    .shape(IconButtonShape::Square)
                                    .style(ButtonStyle::Subtle)
                                    .tooltip({
                                        let action_context = self.action_context.clone();
                                        let title = title.clone();
                                        let action = action.boxed_clone();
                                        move |_window, cx| {
                                            action_context
                                                .as_ref()
                                                .map(|focus| {
                                                    Tooltip::for_action_in(
                                                        title.clone(),
                                                        &*action,
                                                        focus,
                                                        cx,
                                                    )
                                                })
                                                .unwrap_or_else(|| {
                                                    Tooltip::for_action(title.clone(), &*action, cx)
                                                })
                                        }
                                    })
                                    .on_click({
                                        let handler = handler.clone();
                                        move |_, window, cx| {
                                            handler(None, window, cx);
                                            this.update(cx, |this, cx| {
                                                this.rebuild(window, cx);
                                                cx.notify();
                                            })
                                            .ok();
                                        }
                                    });

                                if *show_end_slot_on_hover {
                                    div()
                                        .visible_on_hover("label_container")
                                        .child(icon_button)
                                        .into_any_element()
                                } else {
                                    icon_button.into_any_element()
                                }
                            })
                        },
                    )
                    .on_click({
                        let context = self.action_context.clone();
                        let keep_open_on_confirm = self.keep_open_on_confirm;
                        move |_, window, cx| {
                            handler(context.as_ref(), window, cx);
                            menu.update(cx, |menu, cx| {
                                menu.clicked = true;
                                if keep_open_on_confirm {
                                    menu.rebuild(window, cx);
                                } else {
                                    cx.emit(DismissEvent);
                                }
                            })
                            .ok();
                        }
                    }),
            )
            .into_any_element()
    }

    #[inline(never)]
    fn new_inner(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let _on_blur_subscription = cx.on_blur(
            &focus_handle,
            window,
            |context_menu: &mut ContextMenu, window, cx| {
                if let Some(ignore_until) = context_menu.ignore_blur_until {
                    if Instant::now() < ignore_until {
                        return;
                    } else {
                        context_menu.ignore_blur_until = None;
                    }
                }

                if context_menu.main_menu.is_none() {
                    if let SubmenuState::Open(open_submenu) = &context_menu.submenu_state {
                        let submenu_focus = open_submenu.entity.read(cx).focus_handle.clone();
                        if submenu_focus.contains_focused(window, cx) {
                            return;
                        }
                    }
                }

                context_menu.cancel(&menu::Cancel, window, cx)
            },
        );

        if window.is_a11y_enabled() {
            // When the menu first receives focus (i.e. when it opens), move the
            // selection onto a menu item so assistive technology announces a real
            // item rather than the bare menu container. Per the ARIA menu button
            // pattern, opening a menu places focus on a menu item; for select-style
            // menus we prefer the currently-checked item. We only do this when
            // nothing is selected yet so we don't override an existing selection.
            cx.on_focus_in(&focus_handle, window, |context_menu, window, cx| {
                if context_menu.selected_index.is_none() && !context_menu.suppress_focus_selection {
                    context_menu.select_toggled_or_first(window, cx);
                }
                context_menu.suppress_focus_selection = false;
            })
            .detach();
        }

        Self {
            builder: None,
            items: Vec::new(),
            focus_handle,
            action_context: None,
            selected_index: None,
            delayed: false,
            clicked: false,
            end_slot_action: None,
            key_context: SharedString::new_static("menu"),
            _on_blur_subscription,
            keep_open_on_confirm: false,
            fixed_width: None,
            spacing: ListItemSpacing::default(),
            main_menu: None,
            main_menu_observed_bounds: Rc::new(Cell::new(None)),
            documentation_aside: None,
            aside_trigger_bounds: Rc::new(RefCell::new(HashMap::default())),
            submenu_state: SubmenuState::Closed,
            hover_target: HoverTarget::MainMenu,
            submenu_pointer_origin: None,
            close_submenu_when_mouse_stops: None,
            scroll_handle: ScrollHandle::new(),
            rows_handle: ScrollHandle::new(),
            submenu_trigger_bounds: Rc::new(Cell::new(None)),
            submenu_trigger_mouse_down: false,
            ignore_blur_until: None,
            suppress_focus_selection: !window.is_a11y_enabled(),
        }
    }
}

impl ContextMenuEntry {
    fn has_start_icon(&self) -> bool {
        match self.toggle {
            Some((position, _)) => position == IconPosition::Start,
            None => {
                self.icon_position == IconPosition::Start
                    && (self.icon.is_some()
                        || self.custom_icon_path.is_some()
                        || self.custom_icon_svg.is_some())
            }
        }
    }
}

impl ContextMenuItem {
    fn is_selectable(&self) -> bool {
        match self {
            ContextMenuItem::Header(_)
            | ContextMenuItem::HeaderWithLink(_, _, _)
            | ContextMenuItem::Separator
            | ContextMenuItem::Label { .. } => false,
            ContextMenuItem::Entry(ContextMenuEntry { disabled, .. }) => !disabled,
            ContextMenuItem::CustomEntry { selectable, .. } => *selectable,
            ContextMenuItem::Submenu { .. } => true,
        }
    }

    fn has_start_icon(&self) -> bool {
        match self {
            ContextMenuItem::Entry(entry) => entry.has_start_icon(),
            ContextMenuItem::Submenu { icon, .. } => icon.is_some(),
            ContextMenuItem::Separator
            | ContextMenuItem::Header(_)
            | ContextMenuItem::HeaderWithLink(_, _, _)
            | ContextMenuItem::Label(_)
            | ContextMenuItem::CustomEntry { .. } => false,
        }
    }
}

fn reserves_icon_column(items: &[ContextMenuItem]) -> bool {
    items.iter().any(ContextMenuItem::has_start_icon)
}

fn menu_icon_column(icon: Option<AnyElement>) -> Div {
    h_flex()
        .flex_none()
        .w(POPUP_MENU_METRICS.icon_column_width)
        .justify_center()
        .children(icon)
}

fn menu_row_content(reserve_icon_column: bool, icon: Option<AnyElement>) -> Div {
    h_flex()
        .w_full()
        .gap(POPUP_MENU_METRICS.icon_column_gap)
        .when(reserve_icon_column, |this| {
            this.child(menu_icon_column(icon))
        })
}

fn menu_separator(cx: &App) -> AnyElement {
    div()
        .w_full()
        .flex_none()
        .h(POPUP_MENU_METRICS.separator_height)
        .pt(POPUP_MENU_METRICS.separator_line_offset)
        .px(POPUP_MENU_METRICS.separator_inset)
        .child(
            div()
                .w_full()
                .h(POPUP_MENU_METRICS.separator_line_thickness)
                .bg(cx.theme().colors().border_variant),
        )
        .into_any_element()
}

fn menu_header(
    header: SharedString,
    end_slot: Option<AnyElement>,
    reserve_icon_column: bool,
) -> AnyElement {
    let row = PopupRowMetrics::for_style(PopupRowStyle::Menu);
    let row_content_inset = row.pill_inset_x + row.content_padding_x;
    let icon_column_offset = if reserve_icon_column {
        POPUP_MENU_METRICS.icon_column_width + POPUP_MENU_METRICS.icon_column_gap
    } else {
        px(0.)
    };
    h_flex()
        .w_full()
        .flex_none()
        .min_h(row.row_height())
        .pl(row_content_inset + icon_column_offset)
        .pr(row_content_inset)
        .gap_1()
        .justify_between()
        .child(
            Label::new(header)
                .size(LabelSize::Small)
                .weight(FontWeight::SEMIBOLD)
                .color(Color::Muted),
        )
        .children(end_slot)
        .into_any_element()
}

impl Render for ContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_settings = theme::theme_settings(cx);
        let ui_font_size = theme_settings.ui_font_size(cx);
        let ui_font_family = theme_settings.ui_font(cx).family.clone();
        // Menus can be deferred from inside elements that override the text
        // style (e.g. the editor with a custom `buffer_line_height`), so always
        // apply the default line height to render the same everywhere.
        let line_height = relative(BufferLineHeight::Comfortable.value());
        let window_size = window.viewport_size();
        let rem_size = window.rem_size();
        let is_wide_window = window_size.width / rem_size > rems_from_px(800_f32).0;

        let mut focus_submenu: Option<FocusHandle> = None;

        let submenu_container = match &mut self.submenu_state {
            SubmenuState::Open(open_submenu) => {
                let is_initializing = open_submenu.offset.is_none();

                let computed_offset = if is_initializing {
                    let menu_bounds = self.main_menu_observed_bounds.get();
                    let trigger_bounds = open_submenu
                        .trigger_bounds
                        .or_else(|| self.submenu_trigger_bounds.get());

                    match (menu_bounds, trigger_bounds) {
                        (Some(menu_bounds), Some(trigger_bounds)) => {
                            Some(trigger_bounds.origin.y - menu_bounds.origin.y)
                        }
                        _ => None,
                    }
                } else {
                    None
                };

                if let Some(offset) = open_submenu.offset.or(computed_offset) {
                    if open_submenu.offset.is_none() {
                        open_submenu.offset = Some(offset);
                    }

                    focus_submenu = Some(open_submenu.entity.read(cx).focus_handle.clone());
                    Some((
                        open_submenu.item_index,
                        open_submenu.entity.clone(),
                        offset,
                        open_submenu.flip_left,
                    ))
                } else {
                    None
                }
            }
            _ => None,
        };

        let aside = self.documentation_aside.clone();
        let render_aside = |aside: DocumentationAside, cx: &mut Context<Self>| {
            WithRemSize::new(ui_font_size)
                .occlude()
                .font_family(ui_font_family.clone())
                .line_height(line_height)
                .popup_surface(cx)
                .w_full()
                .p_2()
                .overflow_hidden()
                .when(is_wide_window, |this| this.max_w_96())
                .when(!is_wide_window, |this| this.max_w_48())
                .child((aside.render)(cx))
        };

        let render_menu = |cx: &mut Context<Self>, window: &mut Window| {
            let bounds_cell = self.main_menu_observed_bounds.clone();
            let menu_bounds_measure = canvas(
                {
                    move |bounds, _window, _cx| {
                        bounds_cell.set(Some(bounds));
                    }
                },
                |_bounds, _state, _window, _cx| {},
            )
            .size_full()
            .absolute()
            .top_0()
            .left_0();

            WithRemSize::new(ui_font_size)
                .occlude()
                .font_family(ui_font_family.clone())
                .line_height(line_height)
                .popup_surface(cx)
                .flex()
                .flex_row()
                .flex_shrink_0()
                .child(
                    v_flex()
                        .id("context-menu")
                        .role(Role::Menu)
                        .max_h(vh(0.75, window))
                        .max_w(window_size.width - MENU_WINDOW_MARGIN * 2.)
                        .overflow_x_hidden()
                        .flex_shrink_0()
                        .child(menu_bounds_measure)
                        .when_some(self.fixed_width, |this, width| {
                            this.w(width).overflow_x_hidden()
                        })
                        .when(self.fixed_width.is_none(), |this| {
                            this.min_w(px(200.)).flex_1()
                        })
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll_handle)
                        .track_focus(&self.focus_handle(cx))
                        .key_context(self.key_context.as_ref())
                        .on_action(cx.listener(ContextMenu::select_first))
                        .on_action(cx.listener(ContextMenu::handle_select_last))
                        .on_action(cx.listener(ContextMenu::select_next))
                        .on_action(cx.listener(ContextMenu::select_previous))
                        .on_action(cx.listener(ContextMenu::select_submenu_child))
                        .on_action(cx.listener(ContextMenu::select_submenu_parent))
                        .on_action(cx.listener(ContextMenu::confirm))
                        .on_action(cx.listener(ContextMenu::secondary_confirm))
                        .on_action(cx.listener(ContextMenu::cancel))
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.hover_target = HoverTarget::MainMenu;
                                if let Some(parent) = &this.main_menu {
                                    parent.update(cx, |parent, _| {
                                        parent.hover_target = HoverTarget::Submenu;
                                    });
                                }
                            }
                        }))
                        .on_mouse_down_out(cx.listener(
                            |this, event: &MouseDownEvent, window, cx| {
                                if matches!(&this.submenu_state, SubmenuState::Open(_)) {
                                    if let Some(padded_bounds) = this.padded_submenu_bounds() {
                                        if padded_bounds.contains(&event.position) {
                                            return;
                                        }
                                    }
                                }

                                if let Some(parent) = &this.main_menu {
                                    let overridden_by_parent_trigger = parent
                                        .read(cx)
                                        .submenu_trigger_bounds
                                        .get()
                                        .is_some_and(|bounds| bounds.contains(&event.position));
                                    if overridden_by_parent_trigger {
                                        return;
                                    }
                                }

                                this.cancel(&menu::Cancel, window, cx)
                            },
                        ))
                        .when_some(self.end_slot_action.as_ref(), |el, action| {
                            el.on_boxed_action(&**action, cx.listener(ContextMenu::end_slot))
                        })
                        .when(!self.delayed, |mut el| {
                            for item in self.items.iter() {
                                if let ContextMenuItem::Entry(ContextMenuEntry {
                                    action: Some(action),
                                    disabled: false,
                                    ..
                                }) = item
                                {
                                    el = el.on_boxed_action(
                                        &**action,
                                        cx.listener(ContextMenu::on_action_dispatch),
                                    );
                                }
                            }
                            el
                        })
                        .child({
                            let reserve_icon_column = reserves_icon_column(&self.items);
                            v_flex()
                                .id("context-menu-rows")
                                .track_scroll(&self.rows_handle)
                                .w_full()
                                .py(POPUP_MENU_METRICS.vertical_padding)
                                .children(self.items.iter().enumerate().map(|(ix, item)| {
                                    self.render_menu_item(ix, item, reserve_icon_column, window, cx)
                                }))
                                .when(self.items.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .px_2()
                                            .child(Label::new("No items").color(Color::Muted)),
                                    )
                                })
                        }),
                )
        };

        if let Some(focus_handle) = focus_submenu.as_ref() {
            window.focus(focus_handle, cx);
        }

        if is_wide_window {
            let menu_bounds = self.main_menu_observed_bounds.get();
            let trigger_bounds = self
                .documentation_aside
                .as_ref()
                .and_then(|(ix, _)| self.aside_trigger_bounds.borrow().get(ix).copied());

            let trigger_position = match (menu_bounds, trigger_bounds) {
                (Some(menu_bounds), Some(trigger_bounds)) => {
                    let relative_top = trigger_bounds.origin.y - menu_bounds.origin.y;
                    let height = trigger_bounds.size.height;
                    Some((relative_top, height))
                }
                _ => None,
            };

            let menu = render_menu(cx, window);
            div()
                .relative()
                .child(SurfaceMotion::MENU.present(("context-menu", cx.entity_id()), menu, cx))
                // Only render the aside once we have trigger bounds to avoid flicker.
                .when_some(trigger_position, |this, (top, height)| {
                    this.children(aside.map(|(_, aside)| {
                        h_flex()
                            .absolute()
                            .when(aside.side == DocumentationSide::Left, |el| {
                                el.right_full().mr_1()
                            })
                            .when(aside.side == DocumentationSide::Right, |el| {
                                el.left_full().ml_1()
                            })
                            .top(top)
                            .h(height)
                            .child(render_aside(aside, cx))
                    }))
                })
                .when_some(
                    submenu_container,
                    |this, (ix, submenu, offset, flip_left)| {
                        this.child(
                            self.render_submenu_container(ix, submenu, offset, flip_left, cx),
                        )
                    },
                )
        } else {
            let aside = aside.map(|(_, aside)| render_aside(aside, cx));
            let menu = render_menu(cx, window);
            v_flex()
                .w_full()
                .relative()
                .gap_1()
                .justify_end()
                .children(aside)
                .child(SurfaceMotion::MENU.present(("context-menu", cx.entity_id()), menu, cx))
                .when_some(
                    submenu_container,
                    |this, (ix, submenu, offset, flip_left)| {
                        this.child(
                            self.render_submenu_container(ix, submenu, offset, flip_left, cx),
                        )
                    },
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn focus_menu(menu: &Entity<ContextMenu>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.focus(&menu.focus_handle(cx), cx));
        cx.run_until_parked();
    }

    fn assert_focus_selection(cx: &mut TestAppContext, persistent: bool, a11y_enabled: bool) {
        if !a11y_enabled {
            cx.disable_accessibility();
        }
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });

        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |window, cx| {
                    let build_menu =
                        |menu: ContextMenu, _: &mut Window, _: &mut Context<ContextMenu>| {
                            menu.header("Options")
                                .entry("First", None, |_, _| {})
                                .separator()
                                .item(
                                    ContextMenuEntry::new("Checked")
                                        .toggleable(IconPosition::Start, true),
                                )
                        };
                    if persistent {
                        ContextMenu::build_persistent(window, cx, build_menu)
                    } else {
                        ContextMenu::build(window, cx, build_menu)
                    }
                })
            })
            .expect("open menu window");
        let menu = window.root(cx).expect("menu root");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let focus_events = Rc::new(Cell::new(0));
        cx.update(|window, cx| {
            assert_eq!(window.is_a11y_enabled(), a11y_enabled);
            assert!(!window.is_a11y_active());
            let focus_events = focus_events.clone();
            window
                .on_focus_in(&menu.focus_handle(cx), cx, move |_, _| {
                    focus_events.set(focus_events.get() + 1);
                })
                .detach();
            window.activate_window();
        });
        cx.run_until_parked();

        menu.read_with(&cx, |menu, _| {
            assert_eq!(menu.selected_index, None);
            assert_eq!(menu.suppress_focus_selection, !a11y_enabled);
        });
        focus_menu(&menu, &mut cx);
        assert_eq!(focus_events.get(), 1);
        assert_eq!(
            menu.read_with(&cx, |menu, _| menu.selected_index),
            a11y_enabled.then_some(3),
        );

        cx.dispatch_action(SelectNext);
        assert_eq!(
            menu.read_with(&cx, |menu, _| menu.selected_index),
            Some(1),
            "SelectNext right after opening should select the first selectable entry",
        );
        cx.dispatch_action(SelectNext);
        assert_eq!(menu.read_with(&cx, |menu, _| menu.selected_index), Some(3));
        cx.dispatch_action(SelectPrevious);
        assert_eq!(menu.read_with(&cx, |menu, _| menu.selected_index), Some(1));

        focus_menu(&menu, &mut cx);
        assert_eq!(focus_events.get(), 2);
        assert_eq!(menu.read_with(&cx, |menu, _| menu.selected_index), Some(1));

        menu.update(&mut cx, |menu, cx| {
            menu.clear_selected();
            if a11y_enabled {
                menu.suppress_focus_selection = true;
            }
            cx.notify();
        });
        focus_menu(&menu, &mut cx);
        assert_eq!(focus_events.get(), 3);
        menu.read_with(&cx, |menu, _| {
            assert_eq!(menu.selected_index, None);
            assert_eq!(menu.suppress_focus_selection, !a11y_enabled);
        });

        focus_menu(&menu, &mut cx);
        assert_eq!(focus_events.get(), 4);
        assert_eq!(
            menu.read_with(&cx, |menu, _| menu.selected_index),
            a11y_enabled.then_some(3),
        );
    }

    #[gpui::test]
    fn focus_selection_with_accessibility(cx: &mut TestAppContext) {
        assert_focus_selection(cx, false, true);
    }

    #[gpui::test]
    fn focus_selection_without_accessibility(cx: &mut TestAppContext) {
        assert_focus_selection(cx, false, false);
    }

    #[gpui::test]
    fn persistent_focus_selection_with_accessibility(cx: &mut TestAppContext) {
        assert_focus_selection(cx, true, true);
    }

    #[gpui::test]
    fn persistent_focus_selection_without_accessibility(cx: &mut TestAppContext) {
        assert_focus_selection(cx, true, false);
    }

    #[gpui::test]
    fn confirm_without_selection_dismisses(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        let entry_handler_calls = Rc::new(Cell::new(0));
        let context_menu = cx.update(|window, cx| {
            ContextMenu::build(window, cx, {
                let entry_handler_calls = entry_handler_calls.clone();
                move |menu, _, _| {
                    menu.header("Header").entry("Entry", None, move |_, _| {
                        entry_handler_calls.set(entry_handler_calls.get() + 1);
                    })
                }
            })
        });

        let dismiss_events = Rc::new(Cell::new(0));
        let _subscription = cx.update(|_, cx| {
            let dismiss_events = dismiss_events.clone();
            cx.subscribe(&context_menu, move |_, _: &DismissEvent, _| {
                dismiss_events.set(dismiss_events.get() + 1);
            })
        });

        context_menu.update_in(cx, |context_menu, window, cx| {
            assert_eq!(None, context_menu.selected_index);
            context_menu.confirm(&menu::Confirm, window, cx);
        });
        cx.run_until_parked();

        assert_eq!(
            dismiss_events.get(),
            1,
            "Confirming without a selection should dismiss the menu"
        );
        assert_eq!(
            entry_handler_calls.get(),
            0,
            "Confirming without a selection should not trigger any entry"
        );
    }

    #[gpui::test]
    fn can_navigate_back_over_headers(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        let context_menu = cx.update(|window, cx| {
            ContextMenu::build(window, cx, |menu, _, _| {
                menu.header("First header")
                    .separator()
                    .entry("First entry", None, |_, _| {})
                    .separator()
                    .separator()
                    .entry("Last entry", None, |_, _| {})
                    .header("Last header")
            })
        });

        context_menu.update_in(cx, |context_menu, window, cx| {
            assert_eq!(
                None, context_menu.selected_index,
                "No selection is in the menu initially"
            );

            context_menu.select_first(&SelectFirst, window, cx);
            assert_eq!(
                Some(2),
                context_menu.selected_index,
                "Should select first selectable entry, skipping the header and the separator"
            );

            context_menu.select_next(&SelectNext, window, cx);
            assert_eq!(
                Some(5),
                context_menu.selected_index,
                "Should select next selectable entry, skipping 2 separators along the way"
            );

            context_menu.select_next(&SelectNext, window, cx);
            assert_eq!(
                Some(2),
                context_menu.selected_index,
                "Should wrap around to first selectable entry"
            );
        });

        context_menu.update_in(cx, |context_menu, window, cx| {
            assert_eq!(
                Some(2),
                context_menu.selected_index,
                "Should start from the first selectable entry"
            );

            context_menu.select_previous(&SelectPrevious, window, cx);
            assert_eq!(
                Some(5),
                context_menu.selected_index,
                "Should wrap around to previous selectable entry (last)"
            );

            context_menu.select_previous(&SelectPrevious, window, cx);
            assert_eq!(
                Some(2),
                context_menu.selected_index,
                "Should go back to previous selectable entry (first)"
            );
        });

        context_menu.update_in(cx, |context_menu, window, cx| {
            context_menu.select_first(&SelectFirst, window, cx);
            assert_eq!(
                Some(2),
                context_menu.selected_index,
                "Should start from the first selectable entry"
            );

            context_menu.select_previous(&SelectPrevious, window, cx);
            assert_eq!(
                Some(5),
                context_menu.selected_index,
                "Should wrap around to last selectable entry"
            );
            context_menu.select_next(&SelectNext, window, cx);
            assert_eq!(
                Some(2),
                context_menu.selected_index,
                "Should wrap around to first selectable entry"
            );
        });
    }

    struct MenuAtAnEdge {
        menu: Entity<ContextMenu>,
        right: bool,
    }

    impl Render for MenuAtAnEdge {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(
                div()
                    .absolute()
                    .top_0()
                    .map(|this| {
                        if self.right {
                            this.right_0()
                        } else {
                            this.left_0()
                        }
                    })
                    .child(self.menu.clone()),
            )
        }
    }

    fn init_theme_and_menu_keys(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            cx.bind_keys([
                gpui::KeyBinding::new("down", SelectNext, None),
                gpui::KeyBinding::new("up", SelectPrevious, None),
                gpui::KeyBinding::new("enter", menu::Confirm, None),
            ]);
        });
    }

    fn draw_frames(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
        cx.run_until_parked();
    }

    fn move_mouse_to(selector: &'static str, cx: &mut VisualTestContext) {
        let target = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not painted"));
        cx.simulate_mouse_move(target.center(), None, gpui::Modifiers::none());
        draw_frames(cx);
    }

    fn menu_with_submenu(
        chosen: Rc<RefCell<Vec<&'static str>>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<ContextMenu> {
        ContextMenu::build(window, cx, move |menu, _, _| {
            menu.submenu("More", move |submenu, _, _| {
                ["First", "Second", "Third", "Fourth", "Fifth"]
                    .into_iter()
                    .fold(submenu, |submenu, label| {
                        let chosen = chosen.clone();
                        submenu.entry(label, None, move |_, _| chosen.borrow_mut().push(label))
                    })
            })
            .entry("Cut", None, |_, _| {})
            .entry("Copy", None, |_, _| {})
            .entry("Paste", None, |_, _| {})
            .entry("Delete", None, |_, _| {})
        })
    }

    #[gpui::test]
    fn arrow_keys_move_in_a_submenu_opened_by_a_mouse_that_rests_on_its_row(
        cx: &mut TestAppContext,
    ) {
        init_theme_and_menu_keys(cx);
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                menu_with_submenu(chosen.clone(), window, cx)
            })
            .expect("open menu window")
        });
        let menu = window.root(cx).expect("menu root");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        focus_menu(&menu, &mut cx);
        draw_frames(&mut cx);

        move_mouse_to("MENU_ITEM-More", &mut cx);
        assert!(
            cx.debug_bounds("MENU_ITEM-First").is_some(),
            "the mouse opens the submenu"
        );

        cx.simulate_keystrokes("down");
        draw_frames(&mut cx);
        assert!(
            cx.debug_bounds("MENU_ITEM-First").is_some(),
            "a key press closed the submenu"
        );

        cx.simulate_keystrokes("down");
        draw_frames(&mut cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(*chosen.borrow(), ["Second"]);
    }

    #[gpui::test]
    fn the_mouse_reaches_every_row_of_a_submenu_that_opens_to_the_left(cx: &mut TestAppContext) {
        init_theme_and_menu_keys(cx);
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let (host, cx) = cx.add_window_view(|window, cx| MenuAtAnEdge {
            menu: menu_with_submenu(chosen.clone(), window, cx),
            right: true,
        });
        let menu = host.read_with(cx, |host, _| host.menu.clone());
        focus_menu(&menu, cx);
        draw_frames(cx);

        move_mouse_to("MENU_ITEM-More", cx);
        let trigger = cx
            .debug_bounds("MENU_ITEM-More")
            .expect("the row is painted");
        let first = cx
            .debug_bounds("MENU_ITEM-First")
            .expect("the mouse opens the submenu");
        assert!(
            first.right() <= trigger.left(),
            "the submenu has no room on the right: {first:?}, {trigger:?}"
        );

        move_mouse_to("MENU_ITEM-First", cx);
        move_mouse_to("MENU_ITEM-Second", cx);
        move_mouse_to("MENU_ITEM-Third", cx);
        let third = cx
            .debug_bounds("MENU_ITEM-Third")
            .expect("moving between its rows closed the submenu");
        cx.simulate_click(third.center(), gpui::Modifiers::none());
        assert_eq!(*chosen.borrow(), ["Third"]);
    }

    fn assert_the_mouse_reaches_the_submenu_diagonally(
        at_the_right_edge: bool,
        cx: &mut TestAppContext,
    ) {
        init_theme_and_menu_keys(cx);
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let (host, cx) = cx.add_window_view(|window, cx| MenuAtAnEdge {
            menu: menu_with_submenu(chosen.clone(), window, cx),
            right: at_the_right_edge,
        });
        let menu = host.read_with(cx, |host, _| host.menu.clone());
        focus_menu(&menu, cx);
        draw_frames(cx);
        move_mouse_to("MENU_ITEM-More", cx);

        let start = cx
            .debug_bounds("MENU_ITEM-More")
            .expect("the row is painted")
            .center();
        let end = cx
            .debug_bounds("MENU_ITEM-Fourth")
            .expect("the mouse opens the submenu")
            .center();
        assert_eq!(end.x < start.x, at_the_right_edge);
        for step in 1..=20 {
            let position = start + (end - start) * (step as f32 / 20.);
            cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
            draw_frames(cx);
            assert!(
                cx.debug_bounds("MENU_ITEM-Fourth").is_some(),
                "the submenu closed on the way to it, at {position:?}"
            );
        }
        cx.simulate_click(end, gpui::Modifiers::none());
        assert_eq!(*chosen.borrow(), ["Fourth"]);
    }

    #[gpui::test]
    fn the_mouse_reaches_a_submenu_on_the_right_across_the_rows_below(cx: &mut TestAppContext) {
        assert_the_mouse_reaches_the_submenu_diagonally(false, cx);
    }

    #[gpui::test]
    fn the_mouse_reaches_a_submenu_on_the_left_across_the_rows_below(cx: &mut TestAppContext) {
        assert_the_mouse_reaches_the_submenu_diagonally(true, cx);
    }

    #[gpui::test]
    fn a_submenu_stays_open_when_the_mouse_goes_past_its_far_side(cx: &mut TestAppContext) {
        init_theme_and_menu_keys(cx);
        for right in [false, true] {
            let (host, cx) = cx.add_window_view(|window, cx| MenuAtAnEdge {
                menu: menu_with_submenu(Rc::default(), window, cx),
                right,
            });
            let menu = host.read_with(cx, |host, _| host.menu.clone());
            focus_menu(&menu, cx);
            draw_frames(cx);
            move_mouse_to("MENU_ITEM-More", cx);
            move_mouse_to("MENU_ITEM-First", cx);

            let row = cx.debug_bounds("MENU_ITEM-First").expect("painted");
            let past_the_far_side = if right {
                row.left() - px(60.)
            } else {
                row.right() + px(60.)
            };
            cx.simulate_mouse_move(
                gpui::point(past_the_far_side, row.center().y),
                None,
                gpui::Modifiers::none(),
            );
            draw_frames(cx);
            assert!(
                cx.debug_bounds("MENU_ITEM-First").is_some(),
                "the submenu closed (menu at the right edge: {right})"
            );
        }
    }

    #[gpui::test]
    fn a_submenu_closes_when_the_mouse_goes_to_or_stops_on_another_row(cx: &mut TestAppContext) {
        init_theme_and_menu_keys(cx);
        let (host, cx) = cx.add_window_view(|window, cx| MenuAtAnEdge {
            menu: menu_with_submenu(Rc::default(), window, cx),
            right: false,
        });
        let menu = host.read_with(cx, |host, _| host.menu.clone());
        focus_menu(&menu, cx);
        draw_frames(cx);

        move_mouse_to("MENU_ITEM-More", cx);
        assert!(cx.debug_bounds("MENU_ITEM-First").is_some());
        let trigger = cx.debug_bounds("MENU_ITEM-More").expect("painted").center();
        let below = cx.debug_bounds("MENU_ITEM-Copy").expect("painted").center();
        let straight_down = gpui::point(trigger.x, below.y);
        cx.simulate_mouse_move(straight_down, None, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(
            cx.debug_bounds("MENU_ITEM-First").is_none(),
            "straight down leads to another row, not to the submenu"
        );

        move_mouse_to("MENU_ITEM-More", cx);
        let submenu_row = cx.debug_bounds("MENU_ITEM-Fourth").expect("painted");
        let cut = cx.debug_bounds("MENU_ITEM-Cut").expect("painted").center();
        let progress = (cut.y - trigger.y) / (submenu_row.center().y - trigger.y);
        let on_the_way = gpui::point(
            trigger.x + (submenu_row.center().x - trigger.x) * progress,
            cut.y,
        );
        cx.simulate_mouse_move(on_the_way, None, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(cx.debug_bounds("MENU_ITEM-First").is_some());
        cx.executor().advance_clock(Duration::from_millis(500));
        draw_frames(cx);
        assert!(
            cx.debug_bounds("MENU_ITEM-First").is_none(),
            "the mouse stopped on another row"
        );
    }

    #[gpui::test]
    fn arrow_keys_bring_the_selected_row_of_a_long_menu_into_view(cx: &mut TestAppContext) {
        init_theme_and_menu_keys(cx);
        let (menu, cx) = cx.add_window_view(|window, cx| {
            ContextMenu::new(window, cx, |menu, _, _| {
                (0..40).fold(menu, |menu, index| {
                    menu.entry(format!("Entry {index}"), None, |_, _| {})
                })
            })
        });
        let window_height = px(400.);
        cx.simulate_resize(gpui::size(px(800.), window_height));
        focus_menu(&menu, cx);
        draw_frames(cx);
        let assert_visible = |selector: &'static str, cx: &mut VisualTestContext| {
            let row = cx.debug_bounds(selector).expect("every row is laid out");
            assert!(
                row.top() >= px(0.) && row.bottom() <= window_height * 0.75,
                "{selector} is selected but out of sight: {row:?}"
            );
        };

        cx.simulate_keystrokes("up");
        draw_frames(cx);
        assert_eq!(menu.read_with(cx, |menu, _| menu.selected_index), Some(39));
        assert_visible("MENU_ITEM-Entry 39", cx);

        cx.simulate_keystrokes("down");
        draw_frames(cx);
        assert_eq!(menu.read_with(cx, |menu, _| menu.selected_index), Some(0));
        assert_visible("MENU_ITEM-Entry 0", cx);

        cx.simulate_keystrokes(&["down"; 20].join(" "));
        draw_frames(cx);
        assert_eq!(menu.read_with(cx, |menu, _| menu.selected_index), Some(20));
        assert_visible("MENU_ITEM-Entry 20", cx);
    }

    #[gpui::test]
    fn menu_rows_have_intellij_popup_menu_pitch(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (_menu, cx) = cx.add_window_view(|window, cx| {
            ContextMenu::new(window, cx, |menu, _, _| {
                menu.entry("First", None, |_, _| {})
                    .entry("Second", None, |_, _| {})
            })
        });
        cx.run_until_parked();

        let first = cx
            .debug_bounds("MENU_ITEM-First")
            .expect("the first entry is painted");
        let second = cx
            .debug_bounds("MENU_ITEM-Second")
            .expect("the second entry is painted");
        assert_eq!(
            second.top() - first.top(),
            px(26.),
            "rows are List.rowHeight 24 plus the 1 px PopupMenu.Selection.outerInsets above and below"
        );

        let row = PopupRowMetrics::for_style(PopupRowStyle::Menu);
        assert_eq!(row.pill_height, px(24.));
        assert_eq!(
            POPUP_MENU_METRICS.vertical_padding,
            px(6.),
            "PopupMenu.borderInsets top and bottom"
        );
        assert_eq!(
            POPUP_MENU_METRICS.vertical_padding + row.pill_inset_y,
            px(7.),
            "the first pill still starts 7 px below the border"
        );
    }

    #[test]
    fn icon_column_is_reserved_only_when_an_entry_or_submenu_has_a_start_icon() {
        let plain = || ContextMenuItem::Entry(ContextMenuEntry::new("Plain"));
        let submenu = |icon: Option<IconName>| ContextMenuItem::Submenu {
            label: "Submenu".into(),
            icon,
            icon_color: None,
            builder: Rc::new(
                |menu: ContextMenu, _: &mut Window, _: &mut Context<ContextMenu>| menu,
            ),
        };

        assert!(
            !reserves_icon_column(&[
                plain(),
                ContextMenuItem::Separator,
                ContextMenuItem::Header("Header".into()),
                ContextMenuItem::Label("Label".into()),
                submenu(None),
            ]),
            "a menu without icons must not reserve an empty icon column"
        );
        assert!(
            !reserves_icon_column(&[
                plain(),
                ContextMenuEntry::new("Trailing toggle")
                    .toggleable(IconPosition::End, true)
                    .into(),
                ContextMenuEntry::new("Trailing icon")
                    .icon(IconName::Check)
                    .icon_position(IconPosition::End)
                    .into(),
            ]),
            "trailing icons and toggles do not occupy the leading column"
        );
        assert!(
            reserves_icon_column(&[
                plain(),
                ContextMenuEntry::new("Unchecked")
                    .toggleable(IconPosition::Start, false)
                    .into(),
            ]),
            "an unchecked leading toggle still reserves the column so labels stay aligned"
        );
        assert!(
            reserves_icon_column(&[
                plain(),
                ContextMenuEntry::new("Icon").icon(IconName::Check).into()
            ]),
            "a leading entry icon reserves the column"
        );
        assert!(
            reserves_icon_column(&[plain(), submenu(Some(IconName::Check))]),
            "a submenu icon reserves the column"
        );
    }
}
