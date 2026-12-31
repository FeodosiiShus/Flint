use std::{
    cell::{Cell, RefCell},
    mem,
    rc::Rc,
};

use gpui::{
    Anchor, AnyElement, AnyView, App, Axis, Bounds, DismissEvent, DispatchPhase, Edges, Element,
    ElementId, Entity, EntityId, FocusHandle, Focusable as _, GlobalElementId, HitboxBehavior,
    HitboxId, InteractiveElement, IntoElement, LayoutId, Length, ManagedView, MouseDownEvent,
    ParentElement, Pixels, Point, Style, Window, anchored, deferred, div, point,
    prelude::FluentBuilder, px, size,
};

use crate::{ContextMenu, prelude::*};

pub trait PopoverTrigger: IntoElement + Clickable + Toggleable + 'static {}

impl<T: IntoElement + Clickable + Toggleable + 'static> PopoverTrigger for T {}

impl<T: Clickable> Clickable for gpui::AnimationElement<T>
where
    T: Clickable + 'static,
{
    fn on_click(
        self,
        handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.map_element(|e| e.on_click(handler))
    }

    fn cursor_style(self, cursor_style: gpui::CursorStyle) -> Self {
        self.map_element(|e| e.cursor_style(cursor_style))
    }
}

impl<T: Toggleable> Toggleable for gpui::AnimationElement<T>
where
    T: Toggleable + 'static,
{
    fn toggle_state(self, selected: bool) -> Self {
        self.map_element(|e| e.toggle_state(selected))
    }
}

pub struct PopoverMenuHandle<M>(Rc<RefCell<Option<PopoverMenuHandleState<M>>>>);

impl<M> Clone for PopoverMenuHandle<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M> Default for PopoverMenuHandle<M> {
    fn default() -> Self {
        Self(Rc::default())
    }
}

struct OpenMenu<M> {
    menu: Entity<M>,
    /// What gets the focus back when the menu is dismissed.
    previous_focus_handle: Option<FocusHandle>,
}

struct PopoverMenuHandleState<M> {
    menu_builder: Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<M>>>,
    menu: Rc<RefCell<Option<OpenMenu<M>>>>,
    owner: Rc<Cell<Option<EntityId>>>,
    on_open: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl<M: ManagedView> PopoverMenuHandle<M> {
    pub fn show(&self, window: &mut Window, cx: &mut App) {
        if let Some(state) = self.0.borrow().as_ref() {
            show_menu(
                &state.menu_builder,
                &state.menu,
                &state.owner,
                state.on_open.clone(),
                window,
                cx,
            );
        }
    }

    pub fn hide(&self, cx: &mut App) {
        if let Some(state) = self.0.borrow().as_ref()
            && let Some(open_menu) = state.menu.borrow().as_ref()
        {
            open_menu.menu.update(cx, |_, cx| cx.emit(DismissEvent));
        }
    }

    pub fn toggle(&self, window: &mut Window, cx: &mut App) {
        if let Some(state) = self.0.borrow().as_ref() {
            if state.menu.borrow().is_some() {
                self.hide(cx);
            } else {
                self.show(window, cx);
            }
        }
    }

    pub fn is_deployed(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|state| state.menu.borrow().as_ref().is_some())
    }

    pub fn deployed_menu(&self) -> Option<Entity<M>> {
        self.0.borrow().as_ref().and_then(|state| {
            state
                .menu
                .borrow()
                .as_ref()
                .map(|open_menu| open_menu.menu.clone())
        })
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.0.borrow().as_ref().is_some_and(|state| {
            state
                .menu
                .borrow()
                .as_ref()
                .is_some_and(|open_menu| open_menu.menu.focus_handle(cx).is_focused(window))
        })
    }

    pub fn refresh_menu(
        &self,
        window: &mut Window,
        cx: &mut App,
        new_menu_builder: Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<M>>>,
    ) {
        let show_menu = if let Some(state) = self.0.borrow_mut().as_mut() {
            state.menu_builder = new_menu_builder;
            state.menu.borrow().is_some()
        } else {
            false
        };

        if show_menu {
            self.show(window, cx);
        }
    }
}

/// A trigger with a menu that opens below it. The menu stays below the title
/// bar and inside the window: [`crate::utils::title_bar_extent`] needs no
/// registered theme-settings provider, so laying a popover out never panics
/// for want of one.
pub struct PopoverMenu<M: ManagedView> {
    id: ElementId,
    child_builder: Option<
        Box<
            dyn FnOnce(
                    Rc<RefCell<Option<OpenMenu<M>>>>,
                    Rc<Cell<Option<EntityId>>>,
                    Option<Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<M>> + 'static>>,
                ) -> AnyElement
                + 'static,
        >,
    >,
    menu_builder: Option<Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<M>> + 'static>>,
    anchor: Anchor,
    attach: Option<Anchor>,
    offset: Option<Point<Pixels>>,
    left_side_distance: Option<Pixels>,
    trigger_handle: Option<PopoverMenuHandle<M>>,
    on_open: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    full_width: bool,
    fits_trigger: bool,
}

impl<M: ManagedView> PopoverMenu<M> {
    /// Returns a new [`PopoverMenu`].
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            child_builder: None,
            menu_builder: None,
            anchor: Anchor::TopLeft,
            attach: None,
            offset: None,
            left_side_distance: None,
            trigger_handle: None,
            on_open: None,
            full_width: false,
            fits_trigger: false,
        }
    }

    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    pub fn fits_trigger(mut self) -> Self {
        self.fits_trigger = true;
        self
    }

    pub fn menu(
        mut self,
        f: impl Fn(&mut Window, &mut App) -> Option<Entity<M>> + 'static,
    ) -> Self {
        self.menu_builder = Some(Rc::new(f));
        self
    }

    pub fn with_handle(mut self, handle: PopoverMenuHandle<M>) -> Self {
        self.trigger_handle = Some(handle);
        self
    }

    pub fn trigger<T: PopoverTrigger>(mut self, t: T) -> Self {
        let on_open = self.on_open.clone();
        self.child_builder = Some(Box::new(move |menu, owner, builder| {
            let open = menu.borrow().is_some();
            t.toggle_state(open)
                .when_some(builder, |el, builder| {
                    el.on_click(move |_event, window, cx| {
                        show_menu(&builder, &menu, &owner, on_open.clone(), window, cx)
                    })
                })
                .into_any_element()
        }));
        self
    }

    /// This method prevents the trigger button tooltip from being seen when the menu is open.
    pub fn trigger_with_tooltip<T: PopoverTrigger + ButtonCommon>(
        mut self,
        t: T,
        tooltip_builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        let on_open = self.on_open.clone();
        self.child_builder = Some(Box::new(move |menu, owner, builder| {
            let open = menu.borrow().is_some();
            t.toggle_state(open)
                .when_some(builder, |el, builder| {
                    el.on_click(move |_, window, cx| {
                        show_menu(&builder, &menu, &owner, on_open.clone(), window, cx)
                    })
                    .when(!open, |t| {
                        t.tooltip(move |window, cx| tooltip_builder(window, cx))
                    })
                })
                .into_any_element()
        }));
        self
    }

    /// Defines which corner of the menu to anchor to the attachment point.
    /// By default, it uses the cursor position. Also see the `attach` method.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Defines which corner of the handle to attach the menu's anchor to.
    pub fn attach(mut self, attach: Anchor) -> Self {
        self.attach = Some(attach);
        self
    }

    /// Offsets the position of the content by that many pixels.
    pub fn offset(mut self, offset: Point<Pixels>) -> Self {
        self.offset = Some(offset);
        self
    }

    pub fn left_side_when_cramped(mut self, distance: Pixels) -> Self {
        self.left_side_distance = Some(distance);
        self
    }

    /// Attaches something upon opening the menu.
    pub fn on_open(mut self, on_open: Rc<dyn Fn(&mut Window, &mut App)>) -> Self {
        self.on_open = Some(on_open);
        self
    }

    fn resolved_attach(&self) -> Anchor {
        self.attach
            .unwrap_or(self.attach.unwrap_or(match self.anchor {
                Anchor::TopLeft => Anchor::BottomLeft,
                Anchor::TopCenter => Anchor::BottomCenter,
                Anchor::TopRight => Anchor::BottomRight,
                Anchor::BottomLeft => Anchor::TopLeft,
                Anchor::BottomCenter => Anchor::TopCenter,
                Anchor::BottomRight => Anchor::TopRight,
                Anchor::LeftCenter => Anchor::LeftCenter,
                Anchor::RightCenter => Anchor::RightCenter,
            }))
    }

    fn resolved_offset(&self) -> Point<Pixels> {
        self.offset.unwrap_or(match self.anchor {
            Anchor::TopLeft | Anchor::TopCenter | Anchor::TopRight => point(px(0.), px(4.)),
            Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => {
                point(px(0.), px(-4.))
            }
            Anchor::LeftCenter => point(px(4.), px(0.)),
            Anchor::RightCenter => point(px(-4.), px(0.)),
        })
    }
}

struct CrampedSideMenu {
    anchored: gpui::Anchored,
    preferred_anchor: Anchor,
    attach_point: Point<Pixels>,
    offset: Point<Pixels>,
    left_side_distance: Pixels,
}

impl CrampedSideMenu {
    fn placement(&self, menu_width: Pixels, viewport_width: Pixels) -> (Anchor, Point<Pixels>) {
        let right_side_start = self.attach_point.x + self.offset.x;
        let room_on_the_right = viewport_width - right_side_start;
        let room_on_the_left = right_side_start - self.left_side_distance;
        if menu_width <= room_on_the_right || room_on_the_left <= room_on_the_right {
            return (self.preferred_anchor, self.attach_point);
        }
        (
            self.preferred_anchor.other_side_along(Axis::Horizontal),
            point(
                self.attach_point.x - self.left_side_distance,
                self.attach_point.y,
            ),
        )
    }
}

impl Element for CrampedSideMenu {
    type RequestLayoutState = <gpui::Anchored as Element>::RequestLayoutState;
    type PrepaintState = <gpui::Anchored as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.anchored
            .request_layout(global_id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (anchor, position) = self.placement(bounds.size.width, window.viewport_size().width);
        self.anchored = mem::replace(&mut self.anchored, anchored())
            .anchor(anchor)
            .offset(self.offset)
            .position(position);
        self.anchored
            .prepaint(global_id, inspector_id, bounds, request_layout, window, cx)
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.anchored.paint(
            global_id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        )
    }
}

impl IntoElement for CrampedSideMenu {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

pub(crate) fn invalidate_owner(owner: &Cell<Option<EntityId>>, window: &mut Window, cx: &mut App) {
    if let Some(entity_id) = owner.get() {
        cx.notify(entity_id);
    } else {
        window.refresh();
    }
}

fn show_menu<M: ManagedView>(
    builder: &Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<M>>>,
    menu: &Rc<RefCell<Option<OpenMenu<M>>>>,
    owner: &Rc<Cell<Option<EntityId>>>,
    on_open: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    window: &mut Window,
    cx: &mut App,
) {
    let previous_focus_handle = match menu.borrow().as_ref() {
        // This menu replaces one that is open. That one has the focus, but is gone when this one
        // is dismissed.
        Some(replaced_menu) => replaced_menu.previous_focus_handle.clone(),
        None => window.focused(cx),
    };
    let Some(new_menu) = (builder)(window, cx) else {
        return;
    };
    let menu2 = menu.clone();
    let owner2 = owner.clone();
    let focus_after_dismissal = previous_focus_handle.clone();

    window
        .subscribe(&new_menu, cx, move |modal, _: &DismissEvent, window, cx| {
            if modal.focus_handle(cx).contains_focused(window, cx)
                && let Some(focus_after_dismissal) = focus_after_dismissal.as_ref()
            {
                window.focus(focus_after_dismissal, cx);
            }
            *menu2.borrow_mut() = None;
            invalidate_owner(&owner2, window, cx);
        })
        .detach();

    // Since menus are rendered in a deferred fashion, their focus handles are
    // not linked in the dispatch tree until after the deferred draw callback
    // runs. We need to wait for that to happen before focusing it, so that
    // calling `contains_focused` on the parent's focus handle returns `true`
    // when the menu is focused. This prevents the pane's tab bar buttons from
    // flickering when opening popover menus.
    let focus_handle = new_menu.focus_handle(cx);
    window.on_next_frame(move |window, _cx| {
        window.on_next_frame(move |window, cx| {
            window.focus(&focus_handle, cx);
        });
    });
    *menu.borrow_mut() = Some(OpenMenu {
        menu: new_menu,
        previous_focus_handle,
    });
    invalidate_owner(owner, window, cx);

    if let Some(on_open) = on_open {
        on_open(window, cx);
    }
}

pub struct PopoverMenuElementState<M> {
    menu: Rc<RefCell<Option<OpenMenu<M>>>>,
    owner: Rc<Cell<Option<EntityId>>>,
    child_bounds: Option<Bounds<Pixels>>,
}

impl<M> Clone for PopoverMenuElementState<M> {
    fn clone(&self) -> Self {
        Self {
            menu: Rc::clone(&self.menu),
            owner: Rc::clone(&self.owner),
            child_bounds: self.child_bounds,
        }
    }
}

impl<M> Default for PopoverMenuElementState<M> {
    fn default() -> Self {
        Self {
            menu: Rc::default(),
            owner: Rc::default(),
            child_bounds: None,
        }
    }
}

pub struct PopoverMenuFrameState<M: ManagedView> {
    child_layout_id: Option<LayoutId>,
    child_element: Option<AnyElement>,
    menu_element: Option<AnyElement>,
    menu_handle: Rc<RefCell<Option<OpenMenu<M>>>>,
}

impl<M: ManagedView> Element for PopoverMenu<M> {
    type RequestLayoutState = PopoverMenuFrameState<M>;
    type PrepaintState = Option<HitboxId>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        window.with_element_state(
            global_id.unwrap(),
            |element_state: Option<PopoverMenuElementState<M>>, window| {
                let element_state = element_state.unwrap_or_default();
                element_state.owner.set(Some(window.current_view()));
                let mut menu_layout_id = None;

                let trigger_width = element_state
                    .child_bounds
                    .map(|bounds| bounds.size.width)
                    .unwrap_or(px(0.));
                let menu_element = element_state.menu.borrow().as_ref().map(|open_menu| {
                    // A context menu hosted here stops at the title bar, not the
                    // window edge, so its own height cap agrees with the snap.
                    if let Ok(menu) =
                        AnyView::from(open_menu.menu.clone()).downcast::<ContextMenu>()
                    {
                        menu.update(cx, |menu, _| menu.mark_below_title_bar());
                    }
                    let offset = self.resolved_offset();
                    let top_margin = crate::utils::title_bar_extent(window, cx);
                    let mut anchored = anchored()
                        .snap_to_window_with_margin(Edges {
                            top: top_margin,
                            right: px(8.),
                            bottom: px(8.),
                            left: px(8.),
                        })
                        .anchor(self.anchor)
                        .offset(offset);
                    let attach_point = element_state
                        .child_bounds
                        .map(|child_bounds| child_bounds.corner(self.resolved_attach()));
                    if let Some(attach_point) = attach_point {
                        anchored = anchored.position(attach_point);
                    }
                    // The anchored snap only moves the menu, it never shrinks it:
                    // a menu taller than the room between the title bar and the
                    // bottom margin would run past the lower edge for good. Cap
                    // the container to that room so the menu scrolls inside it.
                    let viewport = window.viewport_size();
                    let menu_container = div()
                        .occlude()
                        .max_h((viewport.height - top_margin - px(8.)).max(px(0.)))
                        .max_w((viewport.width - px(16.)).max(px(0.)))
                        .when(self.fits_trigger, |this| {
                            this.min_w(trigger_width.max(px(180.)))
                        })
                        .child(open_menu.menu.clone());
                    let anchored = anchored.child(menu_container);
                    let positioned = match self.left_side_distance.zip(attach_point) {
                        Some((left_side_distance, attach_point)) => CrampedSideMenu {
                            anchored,
                            preferred_anchor: self.anchor,
                            attach_point,
                            offset,
                            left_side_distance,
                        }
                        .into_any_element(),
                        None => anchored.into_any_element(),
                    };
                    let mut element = deferred(positioned).with_priority(1).into_any();

                    menu_layout_id = Some(element.request_layout(window, cx));
                    element
                });

                let mut child_element = self.child_builder.take().map(|child_builder| {
                    (child_builder)(
                        element_state.menu.clone(),
                        element_state.owner.clone(),
                        self.menu_builder.clone(),
                    )
                });

                if let Some(trigger_handle) = self.trigger_handle.take()
                    && let Some(menu_builder) = self.menu_builder.clone()
                {
                    *trigger_handle.0.borrow_mut() = Some(PopoverMenuHandleState {
                        menu_builder,
                        menu: element_state.menu.clone(),
                        owner: element_state.owner.clone(),
                        on_open: self.on_open.clone(),
                    });
                }

                let child_layout_id = child_element
                    .as_mut()
                    .map(|child_element| child_element.request_layout(window, cx));

                let mut style = Style::default();
                if self.full_width {
                    style.size = size(relative(1.).into(), Length::Auto);
                }

                let layout_id = window.request_layout(
                    style,
                    menu_layout_id.into_iter().chain(child_layout_id),
                    cx,
                );

                (
                    (
                        layout_id,
                        PopoverMenuFrameState {
                            child_element,
                            child_layout_id,
                            menu_element,
                            menu_handle: element_state.menu.clone(),
                        },
                    ),
                    element_state,
                )
            },
        )
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<HitboxId> {
        if let Some(child) = request_layout.child_element.as_mut() {
            child.prepaint(window, cx);
        }

        if let Some(menu) = request_layout.menu_element.as_mut() {
            menu.prepaint(window, cx);
        }

        request_layout.child_layout_id.map(|layout_id| {
            let bounds = window.layout_bounds(layout_id);
            window.with_element_state(global_id.unwrap(), |element_state, _cx| {
                let mut element_state: PopoverMenuElementState<M> = element_state.unwrap();
                element_state.child_bounds = Some(bounds);
                ((), element_state)
            });

            window.insert_hitbox(bounds, HitboxBehavior::Normal).id
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _: Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        child_hitbox: &mut Option<HitboxId>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(mut child) = request_layout.child_element.take() {
            child.paint(window, cx);
        }

        if let Some(mut menu) = request_layout.menu_element.take() {
            menu.paint(window, cx);

            if let Some(child_hitbox) = *child_hitbox {
                let menu_handle = request_layout.menu_handle.clone();
                // Mouse-downing outside the menu dismisses it, so we don't
                // want a click on the toggle to re-open it.
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && child_hitbox.is_hovered(window) {
                        if let Some(open_menu) = menu_handle.borrow().as_ref() {
                            open_menu.menu.update(cx, |_, cx| {
                                cx.emit(DismissEvent);
                            });
                        }
                        cx.stop_propagation();
                    }
                })
            }
        }
    }
}

impl<M: ManagedView> IntoElement for PopoverMenu<M> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

#[cfg(test)]
mod tests;
