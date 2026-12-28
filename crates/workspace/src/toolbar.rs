use crate::ItemHandle;
use gpui::{
    AnyView, App, Context, Div, Entity, EntityId, EventEmitter, Global, KeyContext,
    ParentElement as _, Render, Styled, Window, canvas,
};
use language::LanguageRegistry;
use std::{cell::Cell, rc::Rc, sync::Arc};
use ui::prelude::*;
use ui::{BackgroundImageArea, BackgroundImageTarget, background_image_layer, h_flex, v_flex};

const TOOLBAR_HEIGHT: Pixels = px(36.);
const TOOLBAR_HORIZONTAL_INSET: Pixels = px(16.);
const TOOLBAR_GAP: Pixels = px(8.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarInset {
    #[default]
    Default,
    Search,
}

impl ToolbarInset {
    fn height(self) -> Pixels {
        match self {
            Self::Default => TOOLBAR_HEIGHT,
            Self::Search => px(40.),
        }
    }

    fn horizontal(self) -> Pixels {
        match self {
            Self::Default => TOOLBAR_HORIZONTAL_INSET,
            Self::Search => px(8.),
        }
    }

    fn vertical(self) -> Pixels {
        match self {
            Self::Default => px(0.),
            Self::Search => px(6.),
        }
    }

    fn has_separator(self) -> bool {
        matches!(self, Self::Default)
    }
}

pub struct PaneSearchBarCallbacks {
    pub setup_search_bar:
        fn(Option<Arc<LanguageRegistry>>, &Entity<Toolbar>, &mut Window, &mut App),
    pub wrap_div_with_search_actions: fn(Div, Entity<crate::Pane>) -> Div,
}

impl Global for PaneSearchBarCallbacks {}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ToolbarItemEvent {
    ChangeLocation(ToolbarItemLocation),
}

pub trait ToolbarItemView: Render + EventEmitter<ToolbarItemEvent> {
    fn inset(&self) -> ToolbarInset {
        ToolbarInset::Default
    }
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn crate::ItemHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToolbarItemLocation;

    fn pane_focus_update(
        &mut self,
        _pane_focused: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn toolbar_width_changed(
        &mut self,
        _width: Pixels,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn contribute_context(&self, _context: &mut KeyContext, _cx: &App) {}
}

trait ToolbarItemViewHandle: Send {
    fn id(&self) -> EntityId;
    fn to_any(&self) -> AnyView;
    fn set_active_pane_item(
        &self,
        active_pane_item: Option<&dyn ItemHandle>,
        window: &mut Window,
        cx: &mut App,
    ) -> ToolbarItemLocation;
    fn focus_changed(&mut self, pane_focused: bool, window: &mut Window, cx: &mut App);
    fn toolbar_width_changed(&self, width: Pixels, window: &mut Window, cx: &mut App);
    fn contribute_context(&self, context: &mut KeyContext, cx: &App);
    fn inset(&self, cx: &App) -> ToolbarInset;
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ToolbarItemLocation {
    Hidden,
    PrimaryLeft,
    PrimaryRight,
    Secondary,
    Bottom,
}

impl ToolbarItemLocation {
    fn is_in_top_toolbar(self) -> bool {
        match self {
            Self::PrimaryLeft | Self::PrimaryRight | Self::Secondary => true,
            Self::Hidden | Self::Bottom => false,
        }
    }
}

pub struct Toolbar {
    active_item: Option<Box<dyn ItemHandle>>,
    hidden: bool,
    can_navigate: bool,
    width: Rc<Cell<Option<Pixels>>>,
    items: Vec<(Box<dyn ToolbarItemViewHandle>, ToolbarItemLocation)>,
}

impl Toolbar {
    fn has_any_top_items(&self) -> bool {
        self.items
            .iter()
            .any(|(_item, location)| location.is_in_top_toolbar())
    }

    fn left_items(&self) -> impl Iterator<Item = &dyn ToolbarItemViewHandle> {
        self.items.iter().filter_map(|(item, location)| {
            if *location == ToolbarItemLocation::PrimaryLeft {
                Some(item.as_ref())
            } else {
                None
            }
        })
    }

    fn right_items(&self) -> impl Iterator<Item = &dyn ToolbarItemViewHandle> {
        self.items.iter().filter_map(|(item, location)| {
            if *location == ToolbarItemLocation::PrimaryRight {
                Some(item.as_ref())
            } else {
                None
            }
        })
    }

    fn secondary_items(&self) -> impl Iterator<Item = &dyn ToolbarItemViewHandle> {
        self.items.iter().rev().filter_map(|(item, location)| {
            if *location == ToolbarItemLocation::Secondary {
                Some(item.as_ref())
            } else {
                None
            }
        })
    }

    pub fn bottom_item_views(&self) -> Vec<AnyView> {
        self.items
            .iter()
            .filter(|(_item, location)| *location == ToolbarItemLocation::Bottom)
            .map(|(item, _location)| item.to_any())
            .collect()
    }
}

impl Render for Toolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.has_any_top_items() {
            return div();
        }

        let secondary_items = self.secondary_items().map(|item| item.to_any());
        let measured_width = self.width.clone();
        let toolbar = cx.entity().downgrade();

        let has_left_items = self.left_items().count() > 0;
        let has_right_items = self.right_items().count() > 0;
        let region = ui::ChromeRegion::Toolbar;
        let toolbar_height = ui::chrome_height(region, cx);
        let inset = self
            .items
            .iter()
            .filter(|(_, location)| location.is_in_top_toolbar())
            .map(|(item, _)| item.inset(cx))
            .find(|inset| *inset == ToolbarInset::Search)
            .unwrap_or_default();

        v_flex()
            .debug_selector(|| "pane_toolbar".into())
            .group("toolbar")
            .relative()
            // The editor below takes what is left; it must not squeeze the rows here.
            .flex_none()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let width = bounds.size.width;
                        if measured_width.get() == Some(width) {
                            return;
                        }
                        measured_width.set(Some(width));
                        window.defer(cx, move |window, cx| {
                            toolbar
                                .update(cx, |toolbar, cx| {
                                    for (item, _) in &toolbar.items {
                                        item.toolbar_width_changed(width, window, cx);
                                    }
                                })
                                .ok();
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when_some(toolbar_height, |this, height| this.min_h(height))
            .when(toolbar_height.is_none(), |this| this.min_h(inset.height()))
            .justify_center()
            .px(inset.horizontal())
            .py(inset.vertical())
            .gap(TOOLBAR_GAP)
            .when(inset.has_separator(), |this| {
                this.border_b_1().border_color(ui::separator_color(cx))
            })
            .bg(cx.theme().colors().toolbar_background)
            .child(background_image_layer(
                BackgroundImageTarget::EditorAndTools,
                BackgroundImageArea::Window,
                cx.theme().colors().toolbar_background,
                true,
                gpui::Corners::default(),
            ))
            .when(has_left_items || has_right_items, |this| {
                this.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(TOOLBAR_GAP)
                        .when(has_left_items, |this| {
                            this.child(
                                h_flex()
                                    .flex_auto()
                                    .items_center()
                                    .justify_start()
                                    .overflow_x_hidden()
                                    .children(self.left_items().map(|item| item.to_any())),
                            )
                        })
                        .when(has_right_items, |this| {
                            this.child(
                                h_flex()
                                    .flex_row_reverse()
                                    .when(has_left_items, |this| this.flex_none())
                                    .items_center()
                                    .justify_end()
                                    .children(self.right_items().map(|item| item.to_any())),
                            )
                        }),
                )
            })
            .children(secondary_items)
    }
}

impl Default for Toolbar {
    fn default() -> Self {
        Self::new()
    }
}

impl Toolbar {
    pub fn new() -> Self {
        Self {
            active_item: None,
            items: Default::default(),
            hidden: false,
            can_navigate: true,
            width: Rc::new(Cell::new(None)),
        }
    }

    pub fn set_can_navigate(&mut self, can_navigate: bool, cx: &mut Context<Self>) {
        self.can_navigate = can_navigate;
        cx.notify();
    }

    pub fn add_item<T>(&mut self, item: Entity<T>, window: &mut Window, cx: &mut Context<Self>)
    where
        T: 'static + ToolbarItemView,
    {
        let location = item.set_active_pane_item(self.active_item.as_deref(), window, cx);
        cx.subscribe(&item, |this, item, event, cx| {
            if let Some((_, current_location)) = this
                .items
                .iter_mut()
                .find(|(i, _)| i.id() == item.entity_id())
            {
                match event {
                    ToolbarItemEvent::ChangeLocation(new_location) => {
                        if new_location != current_location {
                            *current_location = *new_location;
                            cx.notify();
                        }
                    }
                }
            }
        })
        .detach();
        if let Some(width) = self.width.get() {
            item.update(cx, |item, cx| item.toolbar_width_changed(width, window, cx));
        }
        self.items.push((Box::new(item), location));
        cx.notify();
    }

    pub fn set_active_item(
        &mut self,
        item: Option<&dyn ItemHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_item = item.map(|item| item.boxed_clone());
        self.hidden = self
            .active_item
            .as_ref()
            .map(|item| !item.show_toolbar(cx))
            .unwrap_or(false);

        for (toolbar_item, current_location) in self.items.iter_mut() {
            let new_location = toolbar_item.set_active_pane_item(item, window, cx);
            if new_location != *current_location {
                *current_location = new_location;
                cx.notify();
            }
        }
    }

    pub fn focus_changed(&mut self, focused: bool, window: &mut Window, cx: &mut Context<Self>) {
        for (toolbar_item, _) in self.items.iter_mut() {
            toolbar_item.focus_changed(focused, window, cx);
        }
    }

    pub fn item_of_type<T: ToolbarItemView>(&self) -> Option<Entity<T>> {
        self.items
            .iter()
            .find_map(|(item, _)| item.to_any().downcast().ok())
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }

    pub fn contribute_context(&self, context: &mut KeyContext, cx: &App) {
        for (item, location) in &self.items {
            if *location != ToolbarItemLocation::Hidden {
                item.contribute_context(context, cx);
            }
        }
    }
}

impl<T: ToolbarItemView> ToolbarItemViewHandle for Entity<T> {
    fn inset(&self, cx: &App) -> ToolbarInset {
        self.read(cx).inset()
    }
    fn id(&self) -> EntityId {
        self.entity_id()
    }

    fn to_any(&self) -> AnyView {
        self.clone().into()
    }

    fn set_active_pane_item(
        &self,
        active_pane_item: Option<&dyn ItemHandle>,
        window: &mut Window,
        cx: &mut App,
    ) -> ToolbarItemLocation {
        self.update(cx, |this, cx| {
            this.set_active_pane_item(active_pane_item, window, cx)
        })
    }

    fn focus_changed(&mut self, pane_focused: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| {
            this.pane_focus_update(pane_focused, window, cx);
            cx.notify();
        });
    }

    fn toolbar_width_changed(&self, width: Pixels, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| {
            this.toolbar_width_changed(width, window, cx);
        });
    }

    fn contribute_context(&self, context: &mut KeyContext, cx: &App) {
        self.read(cx).contribute_context(context, cx)
    }
}
