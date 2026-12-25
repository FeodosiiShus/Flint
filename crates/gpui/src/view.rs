use crate::{
    AnyElement, AnyEntity, AnyWeakEntity, App, AvailableSpace, Bounds, ContentMask, Context,
    Element, ElementId, Entity, EntityId, GlobalElementId, Hsla, InspectorElementId, IntoElement,
    LayoutId, PaintIndex, Pixels, PrepaintStateIndex, Render, RenderOnce, Size, Style,
    StyleRefinement, TextStyle, WeakEntity,
};
use crate::{Empty, Window};
use anyhow::Result;
use collections::FxHashSet;
use refineable::Refineable;
use std::mem;
use std::{
    any::{TypeId, type_name},
    fmt,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

/// A dynamically-typed view handle that can be downcast to a specific `Entity<V>`.
///
/// This is the type-erased counterpart to [`ViewElement`]: it holds an entity plus
/// a function pointer to its render, and is itself a [`View`], so embedding it as an
/// element goes through the same [`ViewElement`] machinery as any other view.
#[derive(Clone, Debug)]
pub struct AnyView {
    entity: AnyEntity,
    render: fn(&AnyView, &mut Window, &mut App) -> AnyElement,
}

impl<V: Render> From<Entity<V>> for AnyView {
    fn from(value: Entity<V>) -> Self {
        AnyView {
            entity: value.into_any(),
            render: any_view::render::<V>,
        }
    }
}

impl AnyView {
    /// Embed this view as a cached [`ViewElement`] laid out at `style`.
    ///
    /// The rendered subtree is recycled from the previous frame unless
    /// [Context::notify] was called on the backing entity since it was rendered
    /// (or [Window::refresh] is called, which ignores caching).
    pub fn cached(self, style: StyleRefinement) -> ViewElement<AnyView> {
        ViewElement::new(self).cached(style)
    }

    /// Convert this to a weak handle.
    pub fn downgrade(&self) -> AnyWeakView {
        AnyWeakView {
            entity: self.entity.downgrade(),
            render: self.render,
        }
    }

    /// Convert this to a [Entity] of a specific type.
    /// If this handle does not contain a view of the specified type, returns itself in an `Err` variant.
    pub fn downcast<T: 'static>(self) -> Result<Entity<T>, Self> {
        match self.entity.downcast() {
            Ok(entity) => Ok(entity),
            Err(entity) => Err(Self {
                entity,
                render: self.render,
            }),
        }
    }

    /// Gets the [TypeId] of the underlying view.
    pub fn entity_type(&self) -> TypeId {
        self.entity.entity_type
    }

    /// The [`EntityId`] of this view.
    pub fn entity_id(&self) -> EntityId {
        self.entity.entity_id()
    }
}

impl PartialEq for AnyView {
    fn eq(&self, other: &Self) -> bool {
        self.entity == other.entity
    }
}

impl Eq for AnyView {}

/// `AnyView` is the type-erased [`View`]: its `render` is a function pointer rather
/// than a concrete type, but it participates in the reactive graph exactly like any
/// other view via [`ViewElement`].
impl View for AnyView {
    fn entity_id(&self) -> Option<EntityId> {
        Some(self.entity.entity_id())
    }

    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.render)(&self, window, cx)
    }
}

impl<V: 'static + Render> IntoElement for Entity<V> {
    type Element = ViewElement<Entity<V>>;

    fn into_element(self) -> Self::Element {
        ViewElement::new(self)
    }

    #[inline(never)]
    fn into_any_element(self) -> AnyElement {
        self.into_element().into_any()
    }
}

impl IntoElement for AnyView {
    type Element = ViewElement<AnyView>;

    fn into_element(self) -> Self::Element {
        ViewElement::new(self)
    }
}

/// A weak, dynamically-typed view handle.
pub struct AnyWeakView {
    entity: AnyWeakEntity,
    render: fn(&AnyView, &mut Window, &mut App) -> AnyElement,
}

impl AnyWeakView {
    /// Upgrade to a strong `AnyView` handle, if the view is still alive.
    pub fn upgrade(&self) -> Option<AnyView> {
        let entity = self.entity.upgrade()?;
        Some(AnyView {
            entity,
            render: self.render,
        })
    }
}

impl<V: 'static + Render> From<WeakEntity<V>> for AnyWeakView {
    fn from(view: WeakEntity<V>) -> Self {
        AnyWeakView {
            entity: view.into(),
            render: any_view::render::<V>,
        }
    }
}

impl PartialEq for AnyWeakView {
    fn eq(&self, other: &Self) -> bool {
        self.entity == other.entity
    }
}

impl std::fmt::Debug for AnyWeakView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnyWeakView")
            .field("entity_id", &self.entity.entity_id)
            .finish_non_exhaustive()
    }
}

mod any_view {
    use crate::{AnyElement, AnyView, App, IntoElement, Render, Window};

    pub(crate) fn render<V: 'static + Render>(
        view: &AnyView,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let view = view.clone().downcast::<V>().unwrap();
        // Record the view's Render type name so the accessibility debug dump can
        // attribute nodes to the view that produced them.
        #[cfg(debug_assertions)]
        window
            .a11y
            .view_type_names
            .insert(view.entity_id(), std::any::type_name::<V>());
        view.update(cx, |view, cx| view.render(window, cx).into_any_element())
    }
}

/// A renderable that participates in GPUI's reactive graph — the unifying model
/// behind [`Render`] and [`RenderOnce`].
///
/// When `entity_id()` returns `Some`, that id becomes the view's identity: it gets
/// a unique element-id space (so internal `use_state` / `.id(..)` never collide
/// across siblings) and `cx.notify()` on that entity re-renders only this view's
/// subtree. `None` behaves like a stateless component.
///
/// You rarely implement `View` directly. `Entity<T: Render>` and any `T: RenderOnce`
/// get a blanket impl below; implement it by hand only when a component needs both
/// parent-supplied props *and* a backing entity for identity.
pub trait View: 'static + Sized {
    /// This view's identity, if it has one. A view typically holds the backing
    /// entity as a field and returns its [`EntityId`] here.
    ///
    /// The id becomes this view's [`ElementId`], so two views keyed on the same
    /// entity must not be rendered at the same position in the element tree
    /// (e.g. as siblings under the same parent): their internal element state
    /// (`use_state`, scroll offsets, etc.) would silently collide. Nesting is
    /// fine — the id is scoped by the parent path.
    fn entity_id(&self) -> Option<EntityId>;

    /// Render this view into an element tree, consuming `self`.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement;
}

/// A stateless component (`RenderOnce`) is a `View` with no identity.
impl<T: RenderOnce> View for T {
    fn entity_id(&self) -> Option<EntityId> {
        None
    }

    #[inline]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        RenderOnce::render(self, window, cx)
    }
}

/// An entity that renders itself (`Render`) is a `View` keyed on its own id.
impl<T: Render> View for Entity<T> {
    fn entity_id(&self) -> Option<EntityId> {
        Some(Entity::entity_id(self))
    }

    #[inline]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.update(cx, |this, cx| {
            Render::render(this, window, cx).into_any_element()
        })
    }
}

impl<T: Render> Entity<T> {
    /// Embed this entity as a cached [`ViewElement`] laid out at `style`.
    ///
    /// The rendered subtree is reused until the entity is notified (or the
    /// cached bounds / text style change). Caching requires a definite size:
    /// a cached view is laid out from `style` and is *not* measured from its
    /// contents. Use [`ViewElement::new`] (or `.child(entity)`) for the
    /// uncached case.
    #[track_caller]
    pub fn cached(self, style: StyleRefinement) -> ViewElement<Entity<T>> {
        ViewElement::new(self).cached(style)
    }
}

/// The element type for [`View`] implementations. Wraps a `View` and hooks it
/// into layout, prepaint, and paint. Constructed via [`ViewElement::new`].
#[doc(hidden)]
pub struct ViewElement<V: View> {
    view: Option<V>,
    entity_id: Option<EntityId>,
    cached_style: Option<StyleRefinement>,
    reused_in_redrawn_parent: bool,
    #[cfg(debug_assertions)]
    source: &'static core::panic::Location<'static>,
}

impl<V: View> ViewElement<V> {
    /// Wrap a [`View`] as an element.
    #[track_caller]
    pub fn new(view: V) -> Self {
        let entity_id = view.entity_id();
        ViewElement {
            entity_id,
            cached_style: None,
            reused_in_redrawn_parent: false,
            view: Some(view),
            #[cfg(debug_assertions)]
            source: core::panic::Location::caller(),
        }
    }

    /// Enable caching of this view's rendered subtree, laid out at `style`.
    /// The composer supplies the layout style because caching skips rendering
    /// the contents to measure them.
    ///
    /// Crate-private on purpose: caching is only sound for entity-backed views,
    /// where [`Context::notify`] is the contract that busts the cache. A stateless
    /// view has no such contract, so a frozen subtree could never be invalidated.
    /// Reach this through [`Entity::cached`] or [`AnyView::cached`], which are
    /// entity-backed by construction.
    pub(crate) fn cached(mut self, style: StyleRefinement) -> Self {
        self.cached_style = Some(style);
        self
    }

    /// Reuse a cached view also while a cached view around it is drawn again, which otherwise draws
    /// everything inside of it. This suits a view that is slow to draw and is notified of
    /// everything it shows, whatever its parent does.
    pub fn reused_in_redrawn_parent(mut self) -> Self {
        self.reused_in_redrawn_parent = true;
        self
    }
}

impl<V: View> IntoElement for ViewElement<V> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

struct ViewElementState {
    prepaint_range: Range<PrepaintStateIndex>,
    paint_range: Range<PaintIndex>,
    cache_key: ViewElementCacheKey,
    accessed_entities: Rc<FxHashSet<EntityId>>,
    /// The draw that the ranges belong to. When a view is reused, the state of the cached views
    /// inside of it is kept, but not their ranges.
    draw_count: u64,
}

struct ViewElementCacheKey {
    bounds: Bounds<Pixels>,
    content_mask: ContentMask<Pixels>,
    text_style: TextStyle,
    on_glass_surface: bool,
    glass_fills: Arc<[Hsla]>,
    /// The opacity the view was painted under: a surface fading in or out repaints it, or its
    /// cached primitives would keep the opacity of the frame they were recorded in.
    opacity: f32,
}

impl<V: View> Element for ViewElement<V> {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        self.entity_id.map(ElementId::View)
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        #[cfg(debug_assertions)]
        return Some(self.source);

        #[cfg(not(debug_assertions))]
        return None;
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        if let Some(entity_id) = self.entity_id {
            // Stateful path: create a reactive boundary.
            let view = &mut self.view;
            request_layout_view(
                entity_id,
                self.cached_style.as_ref(),
                window,
                cx,
                &mut |window, cx| view.take().unwrap().render(window, cx).into_any_element(),
            )
        } else {
            // Stateless path: isolate subtree via type name (no entity identity).
            request_layout_component(type_name::<V>(), window, cx, &mut |window, cx| {
                self.view
                    .take()
                    .unwrap()
                    .render(window, cx)
                    .into_any_element()
            })
        }
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if let Some(entity_id) = self.entity_id {
            // Stateful path.
            prepaint_view(
                entity_id,
                global_id,
                bounds,
                self.reused_in_redrawn_parent,
                element,
                window,
                cx,
                &mut |window, cx| {
                    self.view
                        .take()
                        .unwrap()
                        .render(window, cx)
                        .into_any_element()
                },
            )
        } else {
            // Stateless path: just prepaint the element.
            prepaint_component(type_name::<V>(), element, window, cx)
        }
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        element: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(entity_id) = self.entity_id {
            // Stateful path.
            paint_view(
                entity_id,
                self.cached_style.is_some(),
                global_id,
                element,
                window,
                cx,
            );
        } else {
            // Stateless path: just paint the element.
            paint_component(std::any::type_name::<V>(), element, window, cx);
        }
    }
}

/// A view that renders nothing
pub struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[inline(never)]
fn request_layout_view(
    entity_id: EntityId,
    cached_style: Option<&StyleRefinement>,
    window: &mut Window,
    cx: &mut App,
    render: &mut dyn FnMut(&mut Window, &mut App) -> AnyElement,
) -> (LayoutId, Option<AnyElement>) {
    window.with_rendered_view(entity_id, |window| {
        let caching_disabled = window.is_inspector_picking(cx);
        match cached_style {
            Some(style) if !caching_disabled => {
                let mut root_style = Style::default();
                root_style.refine(style);
                let layout_id = window.request_layout(root_style, None, cx);
                (layout_id, None)
            }
            _ => {
                let mut element = render(window, cx);
                let layout_id = element.request_layout(window, cx);
                (layout_id, Some(element))
            }
        }
    })
}

#[inline(never)]
fn request_layout_component(
    name: &'static str,
    window: &mut Window,
    cx: &mut App,
    render: &mut dyn FnMut(&mut Window, &mut App) -> AnyElement,
) -> (LayoutId, Option<AnyElement>) {
    window.with_id(ElementId::from(name), |window| {
        let mut element = render(window, cx);
        let layout_id = element.request_layout(window, cx);
        (layout_id, Some(element))
    })
}

#[inline(never)]
fn prepaint_view(
    entity_id: EntityId,
    global_id: Option<&GlobalElementId>,
    bounds: Bounds<Pixels>,
    reused_in_redrawn_parent: bool,
    element: &mut Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
    render: &mut dyn FnMut(&mut Window, &mut App) -> AnyElement,
) -> Option<AnyElement> {
    window.set_view_id(entity_id);
    window.with_rendered_view(entity_id, |window| {
        if let Some(mut element) = element.take() {
            element.prepaint(window, cx);
            return Some(element);
        }

        window.with_element_state::<ViewElementState, _>(
            global_id.unwrap(),
            |element_state, window| {
                let content_mask = window.content_mask();
                let text_style = window.text_style();
                let on_glass_surface = window.on_glass_surface();
                let opacity = window.element_opacity();

                if let Some(mut element_state) = element_state
                    && element_state.cache_key.bounds == bounds
                    && element_state.cache_key.content_mask == content_mask
                    && element_state.cache_key.text_style == text_style
                    && element_state.cache_key.on_glass_surface == on_glass_surface
                    && (Arc::ptr_eq(&element_state.cache_key.glass_fills, &window.glass_fills)
                        || element_state.cache_key.glass_fills == window.glass_fills)
                    && element_state.cache_key.opacity == opacity
                    && !window.dirty_views.contains(&entity_id)
                    && (!window.refreshing
                        || (reused_in_redrawn_parent
                            && !window.refreshing_all_views
                            && element_state.draw_count + 1 == window.draw_count))
                {
                    let prepaint_start = window.prepaint_index();
                    window.reuse_prepaint(element_state.prepaint_range.clone());
                    cx.entities
                        .extend_accessed(&element_state.accessed_entities);
                    window
                        .next_frame
                        .cached_view_reads
                        .push((entity_id, element_state.accessed_entities.clone()));
                    let prepaint_end = window.prepaint_index();
                    element_state.prepaint_range = prepaint_start..prepaint_end;
                    element_state.draw_count = window.draw_count;

                    return (None, element_state);
                }

                let glass_fills = window.glass_fills.clone();
                let refreshing = mem::replace(&mut window.refreshing, true);
                let prepaint_start = window.prepaint_index();
                let (element, accessed_entities) = cx.detect_accessed_entities(|cx| {
                    let mut element = render(window, cx);
                    element.layout_as_root(Size::<AvailableSpace>::from(bounds.size), window, cx);
                    element.prepaint_at(bounds.origin, window, cx);
                    element
                });

                let accessed_entities = Rc::new(accessed_entities);
                window
                    .next_frame
                    .cached_view_reads
                    .push((entity_id, accessed_entities.clone()));

                let prepaint_end = window.prepaint_index();
                window.refreshing = refreshing;

                (
                    Some(element),
                    ViewElementState {
                        accessed_entities,
                        draw_count: window.draw_count,
                        prepaint_range: prepaint_start..prepaint_end,
                        paint_range: PaintIndex::default()..PaintIndex::default(),
                        cache_key: ViewElementCacheKey {
                            bounds,
                            content_mask,
                            text_style,
                            on_glass_surface,
                            glass_fills,
                            opacity,
                        },
                    },
                )
            },
        )
    })
}

#[inline(never)]
fn prepaint_component(
    name: &'static str,
    element: &mut Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    window.with_id(ElementId::from(name), |window| {
        element.as_mut().unwrap().prepaint(window, cx);
    });
    Some(element.take().unwrap())
}

#[inline(never)]
fn paint_view(
    entity_id: EntityId,
    cached: bool,
    global_id: Option<&GlobalElementId>,
    element: &mut Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) {
    window.with_rendered_view(entity_id, |window| {
        let caching_disabled = window.is_inspector_picking(cx);
        if cached && !caching_disabled {
            window.with_element_state::<ViewElementState, _>(
                global_id.unwrap(),
                |element_state, window| {
                    let mut element_state = element_state.unwrap();

                    let paint_start = window.paint_index();

                    if let Some(element) = element {
                        let refreshing = mem::replace(&mut window.refreshing, true);
                        element.paint(window, cx);
                        window.refreshing = refreshing;
                    } else {
                        window.reuse_paint(element_state.paint_range.clone());
                    }

                    let paint_end = window.paint_index();
                    element_state.paint_range = paint_start..paint_end;

                    ((), element_state)
                },
            )
        } else {
            element.as_mut().unwrap().paint(window, cx);
        }
    });
}

#[inline(never)]
fn paint_component(
    name: &'static str,
    element: &mut Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) {
    window.with_id(ElementId::Name(name.into()), |window| {
        element.as_mut().unwrap().paint(window, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppContext as _, InteractiveElement as _, ParentElement as _,
        StatefulInteractiveElement as _, Styled as _, TestAppContext, WindowHandle, div, px,
    };
    use std::cell::Cell;

    /// Reads an entity without painting it as a view of its own.
    struct Reader {
        value: Option<Entity<u32>>,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Reader {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            if let Some(value) = &self.value {
                value.read(cx);
            }
            div().size_full()
        }
    }

    struct Host {
        readers: Vec<Entity<Reader>>,
    }

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .children(self.readers.iter().map(|reader| {
                    reader
                        .clone()
                        .cached(StyleRefinement::default().size(px(20.)))
                }))
        }
    }

    /// A window with one cached view for each value, and how often each of them was rendered.
    fn window_reading(
        values: Vec<Option<Entity<u32>>>,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<Host>, Vec<Rc<Cell<usize>>>) {
        let renders: Vec<_> = values.iter().map(|_| Rc::new(Cell::new(0))).collect();
        let window = cx.add_window({
            let renders = renders.clone();
            move |_, cx| Host {
                readers: values
                    .into_iter()
                    .zip(renders)
                    .map(|(value, renders)| cx.new(|_| Reader { value, renders }))
                    .collect(),
            }
        });
        cx.run_until_parked();
        for renders in &renders {
            renders.set(0);
        }
        (window, renders)
    }

    fn counts(renders: &[Rc<Cell<usize>>]) -> Vec<usize> {
        renders.iter().map(|renders| renders.get()).collect()
    }

    #[gpui::test]
    fn notifying_readers_redraws_every_cached_view_that_read_the_entity(cx: &mut TestAppContext) {
        let value = cx.new(|_| 0);
        let (_window, renders) =
            window_reading(vec![Some(value.clone()), None, Some(value.clone())], cx);
        let (_other_window, other_renders) = window_reading(vec![None], cx);

        cx.update(|cx| cx.notify(value.entity_id()));
        cx.run_until_parked();
        assert_eq!(
            counts(&renders),
            [0, 0, 0],
            "a plain notification does not reach a cached view that only reads"
        );

        for round in 1..=3 {
            cx.update(|cx| {
                cx.notify_readers(value.entity_id());
                cx.notify_readers(value.entity_id());
            });
            cx.run_until_parked();
            assert_eq!(counts(&renders), [round, 0, round]);
            assert_eq!(counts(&other_renders), [0]);
        }
    }

    /// A view with colored squares, a click area and a key context, around another view.
    struct Nested {
        name: &'static str,
        color: u32,
        squares: usize,
        shared: Entity<u32>,
        child: Option<Entity<Nested>>,
        reuse_child: bool,
        clicks: usize,
        renders: usize,
    }

    impl Nested {
        fn new(name: &'static str, shared: &Entity<u32>, child: Option<Entity<Nested>>) -> Self {
            Self {
                name,
                color: 0,
                squares: 1,
                shared: shared.clone(),
                child,
                reuse_child: false,
                clicks: 0,
                renders: 0,
            }
        }
    }

    impl Render for Nested {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders += 1;
            let color = crate::rgb(self.color + *self.shared.read(cx));
            div()
                .id(self.name)
                .key_context(self.name)
                .size_full()
                .on_click(cx.listener(|this, _, _, _| this.clicks += 1))
                .children((0..self.squares).map(|index| {
                    div()
                        .id(index)
                        .size(px(5.))
                        .bg(color)
                        .cursor_pointer()
                        .child(format!("{index}"))
                }))
                .children(self.child.clone().map(|child| {
                    let child = child.cached(StyleRefinement::default().size_full());
                    div()
                        .absolute()
                        .top(px(100.))
                        .left(px(10.))
                        .size(px(100.))
                        .child(if self.reuse_child {
                            child.reused_in_redrawn_parent()
                        } else {
                            child
                        })
                }))
        }
    }

    struct NestedWindow {
        window: WindowHandle<Nested>,
        views: Vec<Entity<Nested>>,
    }

    impl NestedWindow {
        /// Root, parent, child and grandchild, each cached in the one before it.
        fn open(shared: &Entity<u32>, reuse_child: bool, cx: &mut TestAppContext) -> Self {
            let grandchild = cx.new(|_| Nested::new("grandchild", shared, None));
            let child = cx.new(|_| Nested::new("child", shared, Some(grandchild.clone())));
            let parent = cx.new(|_| Nested {
                reuse_child,
                ..Nested::new("parent", shared, Some(child.clone()))
            });
            let window = cx.add_window(|_, _| Nested::new("root", shared, Some(parent.clone())));
            let root = window.root(cx).unwrap();
            cx.run_until_parked();
            Self {
                window,
                views: vec![root, parent, child, grandchild],
            }
        }

        fn change(&self, view: usize, cx: &mut TestAppContext) {
            self.views[view].update(cx, |view, cx| {
                view.color += 0x10;
                view.squares = view.squares % 4 + 1;
                cx.notify();
            });
            cx.run_until_parked();
        }

        fn renders(&self, view: usize, cx: &TestAppContext) -> usize {
            self.views[view].read_with(cx, |view, _| view.renders)
        }

        /// Everything the frame consists of, without the IDs that differ between windows.
        fn frame(&self, cx: &mut TestAppContext) -> Vec<String> {
            self.window
                .update(cx, |_, window, _| {
                    let frame = &window.rendered_frame;
                    let quads = frame.scene.quads.iter().map(|quad| {
                        format!(
                            "{} {:?} {:?} {:?}",
                            quad.order, quad.bounds, quad.content_mask, quad.background
                        )
                    });
                    let glyphs = frame
                        .scene
                        .monochrome_sprites
                        .iter()
                        .map(|glyph| format!("{} {:?}", glyph.order, glyph.bounds));
                    let hitboxes = frame
                        .hitboxes
                        .iter()
                        .map(|hitbox| format!("{:?} {:?}", hitbox.bounds, hitbox.content_mask));
                    let counts = format!(
                        "{} {} {}",
                        frame.mouse_listeners.iter().flatten().count(),
                        frame.cursor_styles.len(),
                        frame.element_states.len(),
                    );
                    quads
                        .chain(glyphs)
                        .chain(hitboxes)
                        .chain(frame.dispatch_tree.describe())
                        .chain([counts])
                        .collect()
                })
                .unwrap()
        }

        fn refresh(&self, cx: &mut TestAppContext) {
            self.window
                .update(cx, |_, window, _| window.refresh())
                .unwrap();
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn a_nested_cached_view_is_reused_in_a_redrawn_parent_only_on_request(cx: &mut TestAppContext) {
        let shared = cx.new(|_| 0);
        for reuse_child in [false, true] {
            let nested = NestedWindow::open(&shared, reuse_child, cx);
            let before = nested.renders(2, cx);
            for _ in 0..10 {
                nested.change(1, cx);
            }
            assert_eq!(
                nested.renders(2, cx) - before,
                if reuse_child { 0 } else { 10 }
            );

            let before = nested.renders(2, cx);
            nested.change(2, cx);
            nested.change(3, cx);
            nested.refresh(cx);
            assert_eq!(nested.renders(2, cx) - before, 3);

            let before = nested.renders(2, cx);
            nested.change(1, cx);
            shared.update(cx, |_, cx| cx.notify_readers());
            cx.run_until_parked();
            assert_eq!(
                nested.renders(2, cx) - before,
                if reuse_child { 1 } else { 2 },
                "the child reads the entity"
            );
        }
    }

    #[gpui::test(iterations = 20)]
    fn reusing_nested_views_draws_the_same_as_drawing_everything(
        cx: &mut TestAppContext,
        mut rng: rand::rngs::StdRng,
    ) {
        use rand::Rng as _;

        let shared = cx.new(|_| 0);
        let reusing = NestedWindow::open(&shared, true, cx);
        let redrawing = NestedWindow::open(&shared, false, cx);
        for _ in 0..30 {
            // The root grows in front of its parent, which is then reused as a whole.
            let changed = rng.random_range(0..5);
            if changed < 4 {
                reusing.change(changed, cx);
                redrawing.change(changed, cx);
            } else {
                shared.update(cx, |shared, cx| {
                    *shared += 1;
                    cx.notify_readers();
                });
                cx.run_until_parked();
            }
            redrawing.refresh(cx);
            assert_eq!(reusing.frame(cx), redrawing.frame(cx), "after {changed}");
        }

        let mut cx = crate::VisualTestContext::from_window(reusing.window.into(), cx);
        for _ in 0..10 {
            reusing.change(1, &mut cx);
        }
        // The root, parent and child put the view inside of them 10 to the right and 100 down.
        cx.simulate_click(crate::point(px(80.), px(310.)), crate::Modifiers::none());
        assert_eq!(
            reusing.views[3].read_with(&cx, |view, _| view.clicks),
            1,
            "input reaches a view that was reused many times"
        );
    }

    #[gpui::test]
    fn notifying_readers_works_from_inside_an_update_of_their_window(cx: &mut TestAppContext) {
        let value = cx.new(|_| 0);
        let (window, renders) = window_reading(vec![Some(value.clone())], cx);
        window
            .update(cx, |_, _, cx| {
                value.update(cx, |_, cx| cx.notify_readers());
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(counts(&renders), [1]);
    }

    #[gpui::test]
    fn notifying_readers_leaves_views_alone_that_stopped_reading(cx: &mut TestAppContext) {
        let value = cx.new(|_| 0);
        let (window, renders) = window_reading(vec![Some(value.clone())], cx);
        window
            .update(cx, |host, _, cx| {
                host.readers[0].update(cx, |reader, cx| {
                    reader.value = None;
                    cx.notify();
                })
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(counts(&renders), [1]);

        cx.update(|cx| cx.notify_readers(value.entity_id()));
        cx.run_until_parked();
        assert_eq!(counts(&renders), [1]);
    }
}
