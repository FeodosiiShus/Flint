#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use breadcrumbs::{Breadcrumbs, RenderBreadcrumbText};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Font,
    IntoElement, Render, SharedString, Subscription, TestAppContext, UpdateGlobal as _,
    VisualTestContext, Window, div,
};
use settings::SettingsStore;
use workspace::{
    ToolbarItemEvent, ToolbarItemLocation, ToolbarItemView,
    item::{HighlightedText, Item, ItemEvent, ItemHandle},
};

struct BreadcrumbTestItem {
    focus_handle: FocusHandle,
    location: ToolbarItemLocation,
    segments: Option<Vec<HighlightedText>>,
    font: Option<Font>,
    has_prefix: bool,
    breadcrumbs_calls: Cell<usize>,
    prefix_calls: Cell<usize>,
    callback_calls: Cell<usize>,
    callback_segment_count: Cell<usize>,
    callback_first_segment: RefCell<Option<String>>,
    callback_font_present: Cell<bool>,
    callback_prefix_present: Cell<bool>,
    callback_flag: Cell<bool>,
}

impl BreadcrumbTestItem {
    fn reset_counters(&self) {
        self.breadcrumbs_calls.set(0);
        self.prefix_calls.set(0);
        self.callback_calls.set(0);
        self.callback_segment_count.set(usize::MAX);
        *self.callback_first_segment.borrow_mut() = None;
        self.callback_font_present.set(false);
        self.callback_prefix_present.set(false);
        self.callback_flag.set(false);
    }

    fn new(
        cx: &mut Context<Self>,
        segments: Option<Vec<HighlightedText>>,
        font: Option<Font>,
        location: ToolbarItemLocation,
        has_prefix: bool,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            location,
            segments,
            font,
            has_prefix,
            breadcrumbs_calls: Cell::new(0),
            prefix_calls: Cell::new(0),
            callback_calls: Cell::new(0),
            callback_segment_count: Cell::new(usize::MAX),
            callback_first_segment: RefCell::new(None),
            callback_font_present: Cell::new(false),
            callback_prefix_present: Cell::new(false),
            callback_flag: Cell::new(false),
        }
    }
}

impl Render for BreadcrumbTestItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Focusable for BreadcrumbTestItem {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<ItemEvent> for BreadcrumbTestItem {}

impl Item for BreadcrumbTestItem {
    type Event = ItemEvent;

    fn tab_content_text(&self, _: usize, _: &App) -> SharedString {
        "breadcrumb-test-item".into()
    }

    fn to_item_events(event: &Self::Event, f: &mut dyn FnMut(ItemEvent)) {
        f(*event);
    }

    fn breadcrumb_location(&self, _: &App) -> ToolbarItemLocation {
        self.location
    }

    fn breadcrumbs(&self, _: &App) -> Option<(Vec<HighlightedText>, Option<Font>)> {
        self.breadcrumbs_calls.set(self.breadcrumbs_calls.get() + 1);
        self.segments
            .as_ref()
            .map(|segments| (segments.clone(), self.font.clone()))
    }

    fn breadcrumb_prefix(&self, _: &mut Window, _: &mut Context<Self>) -> Option<AnyElement> {
        self.prefix_calls.set(self.prefix_calls.get() + 1);
        self.has_prefix.then(|| div().into_any_element())
    }
}

fn render_callback(
    segments: Vec<HighlightedText>,
    font: Option<Font>,
    prefix: Option<AnyElement>,
    item: &dyn ItemHandle,
    flag: bool,
    _: &mut Window,
    cx: &App,
) -> AnyElement {
    if let Some(entity) = item.downcast::<BreadcrumbTestItem>() {
        let item = entity.read(cx);
        item.callback_calls.set(item.callback_calls.get() + 1);
        item.callback_segment_count.set(segments.len());
        *item.callback_first_segment.borrow_mut() =
            segments.first().map(|segment| segment.text.to_string());
        item.callback_font_present.set(font.is_some());
        item.callback_prefix_present.set(prefix.is_some());
        item.callback_flag.set(flag);
    }
    div().into_any_element()
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let _state = workspace::AppState::test(cx);
    });
}

fn new_item(
    cx: &mut TestAppContext,
    segments: Option<&[&str]>,
    has_font: bool,
    has_prefix: bool,
    location: ToolbarItemLocation,
) -> Entity<BreadcrumbTestItem> {
    let segments = segments.map(|names| {
        names
            .iter()
            .map(|name| HighlightedText {
                text: SharedString::from((*name).to_string()),
                highlights: Vec::new(),
            })
            .collect()
    });
    let font = has_font.then(Font::default);
    cx.update(|cx| cx.new(|cx| BreadcrumbTestItem::new(cx, segments, font, location, has_prefix)))
}

fn open_breadcrumbs(cx: &mut TestAppContext) -> (Entity<Breadcrumbs>, &mut VisualTestContext) {
    cx.add_window_view(|_, _| Breadcrumbs::new())
}

fn activate(
    breadcrumbs: &Entity<Breadcrumbs>,
    item: Option<&dyn ItemHandle>,
    cx: &mut VisualTestContext,
) -> ToolbarItemLocation {
    breadcrumbs.update_in(cx, |breadcrumbs, window, cx| {
        breadcrumbs.set_active_pane_item(item, window, cx)
    })
}

fn activate_item(
    breadcrumbs: &Entity<Breadcrumbs>,
    item: &Entity<BreadcrumbTestItem>,
    cx: &mut VisualTestContext,
) -> ToolbarItemLocation {
    let location = activate(breadcrumbs, Some(item as &dyn ItemHandle), cx);
    cx.update(|_, _| {});
    item.read_with(cx, |item, _| item.reset_counters());
    location
}

fn render_breadcrumbs(breadcrumbs: &Entity<Breadcrumbs>, cx: &mut VisualTestContext) {
    breadcrumbs.update_in(cx, |breadcrumbs, window, cx| {
        let _element = breadcrumbs.render(window, cx);
    });
}

fn install_callback(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        cx.set_global(RenderBreadcrumbText(render_callback));
    });
}

fn subscribe_events(
    breadcrumbs: &Entity<Breadcrumbs>,
    cx: &mut VisualTestContext,
) -> (Rc<RefCell<Vec<ToolbarItemEvent>>>, Subscription) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let subscription = cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(breadcrumbs, move |_, event: &ToolbarItemEvent, _| {
            events.borrow_mut().push(*event);
        })
    });
    (events, subscription)
}

fn emit_breadcrumb_update(item: &Entity<BreadcrumbTestItem>, cx: &mut VisualTestContext) {
    item.update(cx, |_, cx| cx.emit(ItemEvent::UpdateBreadcrumbs));
    cx.run_until_parked();
}

fn trigger_settings_change(button: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project_panel.get_or_insert_default().button = Some(button);
            });
        });
    });
    cx.run_until_parked();
}

macro_rules! location_cases {
    ($($name:ident: $location:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                let item = new_item(cx, Some(&["src"][..]), false, false, $location);
                let (breadcrumbs, cx) = open_breadcrumbs(cx);
                assert_eq!(activate_item(&breadcrumbs, &item, cx), $location);
                render_breadcrumbs(&breadcrumbs, cx);
                cx.update(|_, cx| {
                    let item = item.read(cx);
                    assert_eq!(item.breadcrumbs_calls.get(), 1);
                    assert_eq!(item.prefix_calls.get(), 1);
                    assert_eq!(item.callback_calls.get(), 0);
                });
                assert_eq!(activate(&breadcrumbs, None, cx), ToolbarItemLocation::Hidden);
            }
        )*
    };
}

location_cases! {
    breadcrumbs_location_hidden_for_item: ToolbarItemLocation::Hidden;
    breadcrumbs_location_primary_left: ToolbarItemLocation::PrimaryLeft;
    breadcrumbs_location_primary_right: ToolbarItemLocation::PrimaryRight;
    breadcrumbs_location_secondary: ToolbarItemLocation::Secondary;
    breadcrumbs_location_bottom: ToolbarItemLocation::Bottom;
}

macro_rules! callback_matrix_cases {
    ($($name:ident: $segments:expr, $font:expr, $prefix:expr, $count:expr, $first:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                let item = new_item(
                    cx,
                    $segments,
                    $font,
                    $prefix,
                    ToolbarItemLocation::PrimaryLeft,
                );
                let (breadcrumbs, cx) = open_breadcrumbs(cx);
                install_callback(cx);
                activate_item(&breadcrumbs, &item, cx);
                render_breadcrumbs(&breadcrumbs, cx);
                cx.update(|_, cx| {
                    let item = item.read(cx);
                    assert_eq!(item.callback_calls.get(), 1);
                    assert_eq!(item.callback_segment_count.get(), $count);
                    assert_eq!(item.callback_first_segment.borrow().as_deref(), $first);
                    assert_eq!(item.callback_font_present.get(), $font);
                    assert_eq!(item.callback_prefix_present.get(), $prefix);
                    assert!(!item.callback_flag.get());
                });
            }
        )*
    };
}

callback_matrix_cases! {
    callback_empty_segments_no_font_no_prefix: Some(&[] as &[&str]), false, false, 0, None;
    callback_empty_segments_no_font_with_prefix: Some(&[] as &[&str]), false, true, 0, None;
    callback_empty_segments_with_font_no_prefix: Some(&[] as &[&str]), true, false, 0, None;
    callback_empty_segments_with_font_with_prefix: Some(&[] as &[&str]), true, true, 0, None;
    callback_one_segment_no_font_no_prefix: Some(&["one"][..]), false, false, 1, Some("one");
    callback_one_segment_no_font_with_prefix: Some(&["one"][..]), false, true, 1, Some("one");
    callback_one_segment_with_font_no_prefix: Some(&["one"][..]), true, false, 1, Some("one");
    callback_one_segment_with_font_with_prefix: Some(&["one"][..]), true, true, 1, Some("one");
    callback_three_segments_no_font_no_prefix: Some(&["alpha", "beta", "gamma"][..]), false, false, 3, Some("alpha");
    callback_three_segments_no_font_with_prefix: Some(&["alpha", "beta", "gamma"][..]), false, true, 3, Some("alpha");
    callback_three_segments_with_font_no_prefix: Some(&["alpha", "beta", "gamma"][..]), true, false, 3, Some("alpha");
    callback_three_segments_with_font_with_prefix: Some(&["alpha", "beta", "gamma"][..]), true, true, 3, Some("alpha");
}

macro_rules! no_callback_segments_cases {
    ($($name:ident: $font:expr, $prefix:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                let item = new_item(
                    cx,
                    Some(&["src", "main.rs"][..]),
                    $font,
                    $prefix,
                    ToolbarItemLocation::Secondary,
                );
                let (breadcrumbs, cx) = open_breadcrumbs(cx);
                activate_item(&breadcrumbs, &item, cx);
                render_breadcrumbs(&breadcrumbs, cx);
                cx.update(|_, cx| {
                    let item = item.read(cx);
                    assert_eq!(item.callback_calls.get(), 0);
                    assert_eq!(item.breadcrumbs_calls.get(), 1);
                    assert_eq!(item.prefix_calls.get(), 1);
                });
            }
        )*
    };
}

no_callback_segments_cases! {
    no_callback_without_global_no_font_no_prefix: false, false;
    no_callback_without_global_no_font_with_prefix: false, true;
    no_callback_without_global_with_font_no_prefix: true, false;
    no_callback_without_global_with_font_with_prefix: true, true;
}

macro_rules! none_segments_global_cases {
    ($($name:ident: $prefix:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                let item = new_item(
                    cx,
                    None,
                    true,
                    $prefix,
                    ToolbarItemLocation::PrimaryLeft,
                );
                let (breadcrumbs, cx) = open_breadcrumbs(cx);
                install_callback(cx);
                activate_item(&breadcrumbs, &item, cx);
                render_breadcrumbs(&breadcrumbs, cx);
                cx.update(|_, cx| {
                    let item = item.read(cx);
                    assert_eq!(item.callback_calls.get(), 0);
                    assert_eq!(item.breadcrumbs_calls.get(), 1);
                    assert_eq!(item.prefix_calls.get(), 0);
                });
            }
        )*
    };
}

none_segments_global_cases! {
    no_segments_with_callback_skips_prefix: false;
    no_segments_with_callback_skips_prefix_when_enabled: true;
}

#[gpui::test]
fn callback_is_not_invoked_without_active_item(cx: &mut TestAppContext) {
    init_test(cx);
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    render_breadcrumbs(&breadcrumbs, cx);
    assert_eq!(
        activate(&breadcrumbs, None, cx),
        ToolbarItemLocation::Hidden
    );
}

#[gpui::test]
fn render_without_callback_global_and_without_active_item_succeeds(cx: &mut TestAppContext) {
    init_test(cx);
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    render_breadcrumbs(&breadcrumbs, cx);
    assert_eq!(
        activate(&breadcrumbs, None, cx),
        ToolbarItemLocation::Hidden
    );
}

#[gpui::test]
fn render_twice_invokes_callback_once_per_render(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["a", "b"][..]),
        true,
        true,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    activate_item(&breadcrumbs, &item, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let item = item.read(cx);
        assert_eq!(item.callback_calls.get(), 2);
        assert_eq!(item.breadcrumbs_calls.get(), 2);
        assert_eq!(item.prefix_calls.get(), 2);
    });
}

#[gpui::test]
fn callback_receives_first_segment_and_font_of_selected_item(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["top", "middle", "leaf"][..]),
        true,
        true,
        ToolbarItemLocation::PrimaryRight,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    activate_item(&breadcrumbs, &item, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let item = item.read(cx);
        assert_eq!(item.callback_segment_count.get(), 3);
        assert_eq!(item.callback_first_segment.borrow().as_deref(), Some("top"));
        assert!(item.callback_font_present.get());
        assert!(item.callback_prefix_present.get());
    });
}

#[gpui::test]
fn callback_is_not_installed_when_global_is_set_after_render(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["a"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    activate_item(&breadcrumbs, &item, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    install_callback(cx);
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let item = item.read(cx);
        assert_eq!(item.callback_calls.get(), 1);
        assert_eq!(item.breadcrumbs_calls.get(), 2);
    });
}

macro_rules! update_event_location_cases {
    ($($name:ident: $location:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                let item = new_item(
                    cx,
                    Some(&["src", "main.rs"][..]),
                    false,
                    false,
                    $location,
                );
                let (breadcrumbs, cx) = open_breadcrumbs(cx);
                activate_item(&breadcrumbs, &item, cx);
                let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
                emit_breadcrumb_update(&item, cx);
                assert_eq!(
                    events.borrow().as_slice(),
                    &[ToolbarItemEvent::ChangeLocation($location)]
                );
            }
        )*
    };
}

update_event_location_cases! {
    update_event_emits_hidden_location: ToolbarItemLocation::Hidden;
    update_event_emits_primary_left_location: ToolbarItemLocation::PrimaryLeft;
    update_event_emits_primary_right_location: ToolbarItemLocation::PrimaryRight;
    update_event_emits_secondary_location: ToolbarItemLocation::Secondary;
    update_event_emits_bottom_location: ToolbarItemLocation::Bottom;
}

#[gpui::test]
fn update_event_emits_once_per_breadcrumb_event(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["src"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    activate_item(&breadcrumbs, &item, cx);
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    emit_breadcrumb_update(&item, cx);
    emit_breadcrumb_update(&item, cx);
    assert_eq!(events.borrow().len(), 2);
    assert!(
        events
            .borrow()
            .iter()
            .all(|event| *event
                == ToolbarItemEvent::ChangeLocation(ToolbarItemLocation::PrimaryLeft))
    );
}

#[gpui::test]
fn update_event_after_clearing_active_item_emits_nothing(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["src"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    activate_item(&breadcrumbs, &item, cx);
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    assert_eq!(
        activate(&breadcrumbs, None, cx),
        ToolbarItemLocation::Hidden
    );
    emit_breadcrumb_update(&item, cx);
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn switching_items_emits_events_for_new_item_location(cx: &mut TestAppContext) {
    init_test(cx);
    let first = new_item(
        cx,
        Some(&["first"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryLeft,
    );
    let second = new_item(
        cx,
        Some(&["second"][..]),
        false,
        false,
        ToolbarItemLocation::Secondary,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    activate_item(&breadcrumbs, &first, cx);
    assert_eq!(
        activate_item(&breadcrumbs, &second, cx),
        ToolbarItemLocation::Secondary
    );
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    emit_breadcrumb_update(&second, cx);
    assert_eq!(
        events.borrow().as_slice(),
        &[ToolbarItemEvent::ChangeLocation(
            ToolbarItemLocation::Secondary
        )]
    );
}

#[gpui::test]
fn switching_items_ignores_previous_item_events(cx: &mut TestAppContext) {
    init_test(cx);
    let first = new_item(
        cx,
        Some(&["first"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryLeft,
    );
    let second = new_item(
        cx,
        Some(&["second"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryRight,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    activate_item(&breadcrumbs, &first, cx);
    activate_item(&breadcrumbs, &second, cx);
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    emit_breadcrumb_update(&first, cx);
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn render_after_switching_items_uses_new_item_segments(cx: &mut TestAppContext) {
    init_test(cx);
    let first = new_item(
        cx,
        Some(&["first_a", "first_b"][..]),
        true,
        true,
        ToolbarItemLocation::PrimaryLeft,
    );
    let second = new_item(
        cx,
        Some(&["second"][..]),
        false,
        false,
        ToolbarItemLocation::PrimaryRight,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    activate_item(&breadcrumbs, &first, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    activate_item(&breadcrumbs, &second, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let first = first.read(cx);
        let second = second.read(cx);
        assert_eq!(first.callback_calls.get(), 1);
        assert_eq!(first.callback_segment_count.get(), 2);
        assert_eq!(second.callback_calls.get(), 1);
        assert_eq!(second.callback_segment_count.get(), 1);
        assert_eq!(
            second.callback_first_segment.borrow().as_deref(),
            Some("second")
        );
        assert!(!second.callback_font_present.get());
    });
}

#[gpui::test]
fn clearing_active_item_stops_rendering_callbacks(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["only"][..]),
        true,
        true,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    activate_item(&breadcrumbs, &item, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    activate(&breadcrumbs, None, cx);
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let item = item.read(cx);
        assert_eq!(item.callback_calls.get(), 1);
        assert_eq!(item.breadcrumbs_calls.get(), 1);
        assert_eq!(item.prefix_calls.get(), 1);
    });
}

macro_rules! settings_location_cases {
    ($($name:ident: $location:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init_test(cx);
                let item = new_item(cx, Some(&["file"][..]), false, false, $location);
                let (breadcrumbs, cx) = open_breadcrumbs(cx);
                activate_item(&breadcrumbs, &item, cx);
                let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
                trigger_settings_change(false, cx);
                assert_eq!(
                    events.borrow().as_slice(),
                    &[ToolbarItemEvent::ChangeLocation($location)]
                );
            }
        )*
    };
}

settings_location_cases! {
    settings_change_emits_hidden_location: ToolbarItemLocation::Hidden;
    settings_change_emits_primary_left_location: ToolbarItemLocation::PrimaryLeft;
    settings_change_emits_primary_right_location: ToolbarItemLocation::PrimaryRight;
    settings_change_emits_secondary_location: ToolbarItemLocation::Secondary;
    settings_change_emits_bottom_location: ToolbarItemLocation::Bottom;
}

#[gpui::test]
fn settings_change_without_active_item_emits_nothing(cx: &mut TestAppContext) {
    init_test(cx);
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    trigger_settings_change(false, cx);
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn settings_change_reevaluates_active_item_location(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["file"][..]),
        false,
        false,
        ToolbarItemLocation::Secondary,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    activate_item(&breadcrumbs, &item, cx);
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    trigger_settings_change(false, cx);
    trigger_settings_change(true, cx);
    assert_eq!(events.borrow().len(), 2);
    assert!(events
        .borrow()
        .iter()
        .all(|event| *event == ToolbarItemEvent::ChangeLocation(ToolbarItemLocation::Secondary)));
}

#[gpui::test]
fn pane_focus_update_renders_active_item(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["src", "lib.rs"][..]),
        true,
        true,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    activate_item(&breadcrumbs, &item, cx);
    breadcrumbs.update_in(cx, |breadcrumbs, window, cx| {
        breadcrumbs.pane_focus_update(true, window, cx);
    });
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let item = item.read(cx);
        assert_eq!(item.callback_calls.get(), 1);
        assert_eq!(item.breadcrumbs_calls.get(), 1);
        assert_eq!(item.prefix_calls.get(), 1);
    });
}

#[gpui::test]
fn pane_focus_update_false_renders_active_item(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["src", "lib.rs"][..]),
        true,
        true,
        ToolbarItemLocation::PrimaryLeft,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    install_callback(cx);
    activate_item(&breadcrumbs, &item, cx);
    breadcrumbs.update_in(cx, |breadcrumbs, window, cx| {
        breadcrumbs.pane_focus_update(false, window, cx);
    });
    render_breadcrumbs(&breadcrumbs, cx);
    cx.update(|_, cx| {
        let item = item.read(cx);
        assert_eq!(item.callback_calls.get(), 1);
        assert_eq!(item.breadcrumbs_calls.get(), 1);
    });
}

#[gpui::test]
fn breadcrumbs_default_has_no_active_item(cx: &mut TestAppContext) {
    init_test(cx);
    let (breadcrumbs, cx) = cx.add_window_view(|_, _| Breadcrumbs::default());
    install_callback(cx);
    render_breadcrumbs(&breadcrumbs, cx);
    assert_eq!(
        activate(&breadcrumbs, None, cx),
        ToolbarItemLocation::Hidden
    );
}

#[gpui::test]
fn activating_same_item_twice_keeps_location(cx: &mut TestAppContext) {
    init_test(cx);
    let item = new_item(
        cx,
        Some(&["same"][..]),
        false,
        true,
        ToolbarItemLocation::PrimaryRight,
    );
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    assert_eq!(
        activate_item(&breadcrumbs, &item, cx),
        ToolbarItemLocation::PrimaryRight
    );
    assert_eq!(
        activate_item(&breadcrumbs, &item, cx),
        ToolbarItemLocation::PrimaryRight
    );
    assert_eq!(
        activate(&breadcrumbs, None, cx),
        ToolbarItemLocation::Hidden
    );
}
