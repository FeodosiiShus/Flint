#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use std::cell::RefCell;
use std::rc::Rc;

use breadcrumbs::{Breadcrumbs, RenderBreadcrumbText};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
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
    segments: Option<Vec<&'static str>>,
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

    fn breadcrumbs(&self, _: &App) -> Option<(Vec<HighlightedText>, Option<gpui::Font>)> {
        let segments = self.segments.as_ref()?.iter().map(|name| HighlightedText {
            text: (*name).into(),
            highlights: Vec::new(),
        });
        Some((segments.collect(), None))
    }

    fn breadcrumb_prefix(&self, _: &mut Window, _: &mut Context<Self>) -> Option<AnyElement> {
        Some(div().into_any_element())
    }
}

thread_local! {
    /// The text of the segments and whether there was a prefix, for every time they were drawn.
    static DRAWN: RefCell<Vec<(Vec<String>, bool)>> = const { RefCell::new(Vec::new()) };
}

fn record(
    segments: Vec<HighlightedText>,
    prefix: Option<AnyElement>,
    _: &dyn ItemHandle,
    _: bool,
    _: &mut Window,
    _: &App,
) -> AnyElement {
    let text = segments.iter().map(|segment| segment.text.to_string());
    DRAWN.with(|drawn| drawn.borrow_mut().push((text.collect(), prefix.is_some())));
    div().into_any_element()
}

fn open_breadcrumbs(cx: &mut TestAppContext) -> (Entity<Breadcrumbs>, &mut VisualTestContext) {
    cx.update(|cx| {
        workspace::AppState::test(cx);
        cx.set_global(RenderBreadcrumbText(record));
    });
    cx.add_window_view(|_, _| Breadcrumbs::new())
}

fn item(
    segments: Option<&[&'static str]>,
    location: ToolbarItemLocation,
    cx: &mut VisualTestContext,
) -> Entity<BreadcrumbTestItem> {
    let segments = segments.map(<[_]>::to_vec);
    cx.update(|_, cx| {
        cx.new(|cx| BreadcrumbTestItem {
            focus_handle: cx.focus_handle(),
            location,
            segments,
        })
    })
}

fn activate(
    breadcrumbs: &Entity<Breadcrumbs>,
    item: Option<&Entity<BreadcrumbTestItem>>,
    cx: &mut VisualTestContext,
) -> ToolbarItemLocation {
    breadcrumbs.update_in(cx, |breadcrumbs, window, cx| {
        let item = item.map(|item| item as &dyn ItemHandle);
        breadcrumbs.set_active_pane_item(item, window, cx)
    })
}

fn draw(breadcrumbs: &Entity<Breadcrumbs>, cx: &mut VisualTestContext) -> Vec<(Vec<String>, bool)> {
    DRAWN.with(|list| list.borrow_mut().clear());
    breadcrumbs.update_in(cx, |breadcrumbs, window, cx| {
        let _element = breadcrumbs.render(window, cx);
    });
    DRAWN.with(|list| list.borrow().clone())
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

#[gpui::test]
fn the_breadcrumbs_of_the_active_item_are_drawn(cx: &mut TestAppContext) {
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    let first = item(
        Some(&["src", "main.rs"]),
        ToolbarItemLocation::PrimaryLeft,
        cx,
    );
    let second = item(Some(&["lib.rs"]), ToolbarItemLocation::Secondary, cx);
    let without = item(None, ToolbarItemLocation::Hidden, cx);
    let cases = [
        (
            Some(&first),
            ToolbarItemLocation::PrimaryLeft,
            vec!["src", "main.rs"],
        ),
        (
            Some(&second),
            ToolbarItemLocation::Secondary,
            vec!["lib.rs"],
        ),
        (Some(&without), ToolbarItemLocation::Hidden, vec![]),
        (None, ToolbarItemLocation::Hidden, vec![]),
    ];
    for (active, location, segments) in cases {
        assert_eq!(activate(&breadcrumbs, active, cx), location);
        let drawn = draw(&breadcrumbs, cx);
        if segments.is_empty() {
            assert!(drawn.is_empty(), "{drawn:?}");
        } else {
            let segments = segments.into_iter().map(str::to_string).collect();
            assert_eq!(drawn, [(segments, true)]);
        }
    }
}

#[gpui::test]
fn only_the_active_item_and_the_settings_move_the_breadcrumbs(cx: &mut TestAppContext) {
    let (breadcrumbs, cx) = open_breadcrumbs(cx);
    let (events, _subscription) = subscribe_events(&breadcrumbs, cx);
    let previous = item(Some(&["a"]), ToolbarItemLocation::PrimaryLeft, cx);
    let active = item(Some(&["b"]), ToolbarItemLocation::Secondary, cx);
    activate(&breadcrumbs, Some(&previous), cx);
    activate(&breadcrumbs, Some(&active), cx);
    let moved = ToolbarItemEvent::ChangeLocation(ToolbarItemLocation::Secondary);

    previous.update(cx, |_, cx| cx.emit(ItemEvent::UpdateBreadcrumbs));
    cx.run_until_parked();
    assert!(events.borrow().is_empty());

    active.update(cx, |_, cx| cx.emit(ItemEvent::UpdateBreadcrumbs));
    cx.run_until_parked();
    assert_eq!(events.borrow_mut().drain(..).collect::<Vec<_>>(), [moved]);

    cx.update(|_, cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project_panel.get_or_insert_default().button = Some(false);
            });
        });
    });
    cx.run_until_parked();
    assert_eq!(events.borrow_mut().drain(..).collect::<Vec<_>>(), [moved]);

    activate(&breadcrumbs, None, cx);
    active.update(cx, |_, cx| cx.emit(ItemEvent::UpdateBreadcrumbs));
    cx.run_until_parked();
    assert!(events.borrow().is_empty());
}
