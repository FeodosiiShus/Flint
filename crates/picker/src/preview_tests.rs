use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, Render, Task, TestAppContext, VisualTestContext, Window, point, px, size,
};
use ui::{ListItem, prelude::*};

use crate::preview::Update;
use crate::shape::{Centered, PositionAndShape, PreviewSize, Shape};
use crate::{Picker, PickerDelegate, PreviewBackend, PreviewLayout, RelativeHeight, RelativeWidth};

struct TestPreview;

impl PreviewBackend for TestPreview {
    fn update(&self, _update: Update, _window: &mut Window, _cx: &mut App) {}

    fn render(&self, _layout: PreviewLayout, _cx: &mut App) -> AnyElement {
        div().size_full().into_any_element()
    }

    fn adjust_to_new_size(&self, _window: &mut Window, _cx: &mut App) {}

    fn clear(&self, _cx: &mut App) {}
}

struct TestDelegate {
    count: usize,
    selected: usize,
}

impl TestDelegate {
    fn new(count: usize) -> Self {
        Self { count, selected: 0 }
    }
}

impl PickerDelegate for TestDelegate {
    type ListItem = ListItem;

    fn name() -> &'static str {
        "preview_tests"
    }

    fn match_count(&self) -> usize {
        self.count
    }

    fn selected_index(&self) -> usize {
        self.selected
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.selected = ix;
    }

    fn confirm(&mut self, _secondary: bool, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Search".into()
    }

    fn update_matches(
        &mut self,
        _query: String,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        Task::ready(())
    }

    fn dismissed(&mut self, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {}

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        Some(
            ListItem::new(ix)
                .inset(true)
                .toggle_state(selected)
                .child(Label::new(format!("Item {ix}"))),
        )
    }
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(db::AppDatabase::test_new());
        let store = settings::SettingsStore::test(cx);
        cx.set_global(store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

struct PickerHost {
    picker: Entity<Picker<TestDelegate>>,
}

impl Render for PickerHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().items_center().child(self.picker.clone())
    }
}

fn build_hosted_picker(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut Context<Picker<TestDelegate>>) -> Picker<TestDelegate>
    + 'static,
) -> (Entity<Picker<TestDelegate>>, &mut VisualTestContext) {
    let (host, cx) = cx.add_window_view(|window, cx| {
        let picker = cx.new(|cx| build(window, cx));
        PickerHost { picker }
    });
    let picker = host.read_with(cx, |host, _| host.picker.clone());
    (picker, cx)
}

fn build_picker(
    cx: &mut TestAppContext,
    count: usize,
) -> (Entity<Picker<TestDelegate>>, &mut VisualTestContext) {
    build_hosted_picker(cx, move |window, cx| {
        let preview = Arc::new(TestPreview) as Arc<dyn PreviewBackend>;
        Picker::uniform_list_with_preview(TestDelegate::new(count), preview, window, cx)
    })
}

fn wait_for_picker_writes(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let store = cx.update(|_, cx| db::kvp::KeyValueStore::global(cx));
    gpui::block_on(
        store
            .scoped("preview_tests_barrier")
            .write("barrier".into(), String::new()),
    )
    .expect("the barrier is written");
}

fn stored_shape(cx: &mut VisualTestContext, layout: PreviewLayout) -> Centered {
    wait_for_picker_writes(cx);
    cx.update(|_, cx| {
        match crate::persistence::try_load_shape(TestDelegate::name(), layout, cx)
            .expect("the picker shape is readable")
            .expect("the picker shape is stored")
        {
            Shape::HorizontallyCentered(centered) => centered,
            Shape::Resizing(_) => panic!("the stored picker shape is centered"),
        }
    })
}

fn stored_last_layout(cx: &mut VisualTestContext) -> Option<PreviewLayout> {
    wait_for_picker_writes(cx);
    cx.update(|_, cx| {
        crate::persistence::load_last_preview_layout(TestDelegate::name(), cx)
            .expect("the last preview layout is readable")
    })
}

fn set_layout(
    picker: &gpui::Entity<Picker<TestDelegate>>,
    layout: PreviewLayout,
    cx: &mut VisualTestContext,
) {
    picker.update(cx, |picker, _| {
        picker.preview.as_mut().expect("preview").layout = layout;
        picker
            .delegate
            .preview_layout_changed(layout == PreviewLayout::Right);
        picker.shape = Shape::HorizontallyCentered(picker.default_shape_for_layout(layout));
    });
}

fn surface_bounds(cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    let surfaces = cx.debug_bounds_with_prefix("SURFACE-Popup");
    assert_eq!(surfaces.len(), 1, "{surfaces:?}");
    surfaces[0].1
}

fn double_click(cx: &mut VisualTestContext, position: Point<Pixels>) {
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
    }
}

#[gpui::test]
async fn dragging_the_below_divider_moves_the_preview_by_the_drag_with_a_footer(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let (picker, cx) = build_picker(cx, 8);
    set_layout(&picker, PreviewLayout::Below, cx);
    draw(cx);

    let surface = surface_bounds(cx);
    let before = cx.debug_bounds("picker_preview").expect("preview is drawn");
    assert!(
        before.bottom() < surface.bottom() - px(30.),
        "the footer stands below the preview: {before:?} in {surface:?}"
    );

    let start = point(before.center().x, before.top() + px(1.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        start + point(px(0.), px(3.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    let end = start + point(px(0.), px(40.));
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    draw(cx);

    let after = cx.debug_bounds("picker_preview").expect("preview is drawn");
    let moved = after.top() - before.top();
    assert!(
        (moved - px(40.)).abs() <= px(1.),
        "the divider follows the drag: {before:?} became {after:?}"
    );
    assert_eq!(after.bottom(), before.bottom(), "the footer stays in place");
    assert_eq!(surface_bounds(cx), surface, "the outer size is unchanged");
}

#[gpui::test]
async fn shell_preview_layouts_keep_their_own_shapes(cx: &mut TestAppContext) {
    init_test(cx);
    let (picker, cx) = build_hosted_picker(cx, |window, cx| {
        let preview = Arc::new(TestPreview) as Arc<dyn PreviewBackend>;
        Picker::uniform_list_with_preview(TestDelegate::new(40), preview, window, cx)
            .shell_style()
            .initial_width(rems_from_px(558_f32))
            .max_height(RelativeHeight::pixels(px(379.)))
    });
    set_layout(&picker, PreviewLayout::Hidden, cx);
    draw(cx);
    assert_eq!(surface_bounds(cx).size, size(px(560.), px(451.)));

    set_layout(&picker, PreviewLayout::Right, cx);
    draw(cx);
    assert_eq!(surface_bounds(cx).size, size(px(1080.), px(480.)));

    set_layout(&picker, PreviewLayout::Below, cx);
    draw(cx);
    let surface = surface_bounds(cx);
    assert_eq!(surface.size.width, px(640.));
    let preview = cx.debug_bounds("picker_preview").expect("preview is drawn");
    assert_eq!(preview.size.width, px(638.));
    assert!(
        preview.top() > surface.top() + px(40.),
        "the preview is below"
    );
}

#[gpui::test]
async fn a_narrow_window_puts_the_preview_below(cx: &mut TestAppContext) {
    init_test(cx);
    let (picker, cx) = build_hosted_picker(cx, |window, cx| {
        let preview = Arc::new(TestPreview) as Arc<dyn PreviewBackend>;
        Picker::uniform_list_with_preview(TestDelegate::new(8), preview, window, cx).shell_style()
    });
    set_layout(&picker, PreviewLayout::Right, cx);
    cx.simulate_resize(size(px(1100.), px(800.)));
    draw(cx);

    let rendered = picker.update_in(cx, |picker, window, _| {
        picker.preview_layout_rendered(window)
    });
    assert_eq!(rendered, Some(PreviewLayout::Below));
    let surface = surface_bounds(cx);
    assert_eq!(surface.size.width, px(640.));
    let preview = cx.debug_bounds("picker_preview").expect("preview is drawn");
    assert_eq!(preview.left(), surface.left() + px(1.));
    assert_eq!(preview.size.width, px(638.));
    assert!(preview.top() > surface.top() + px(40.));
}

#[gpui::test]
async fn a_hidden_preview_has_a_footer_button_that_opens_it(cx: &mut TestAppContext) {
    init_test(cx);
    let (picker, cx) = build_picker(cx, 8);
    set_layout(&picker, PreviewLayout::Hidden, cx);
    draw(cx);

    let surface = surface_bounds(cx);
    let preview_button = point(surface.left() + px(25.), surface.bottom() - px(18.));
    cx.simulate_click(preview_button, Modifiers::none());
    draw(cx);

    let layout = picker.read_with(cx, |picker, _| picker.preview_layout());
    assert_eq!(layout, Some(PreviewLayout::Right));
    assert!(cx.debug_bounds("picker_preview").is_some());
}

#[gpui::test]
async fn resizing_the_forced_below_layout_keeps_the_stored_wide_shape(cx: &mut TestAppContext) {
    init_test(cx);
    let (picker, cx) = build_picker(cx, 8);
    set_layout(&picker, PreviewLayout::Right, cx);
    draw(cx);
    let wide_before = surface_bounds(cx);
    assert_eq!(wide_before.size, size(px(960.), px(420.)));

    let edge = point(wide_before.right() - px(1.), wide_before.center().y);
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        edge + point(px(40.), px(0.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        edge + point(px(40.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    draw(cx);
    let wide = surface_bounds(cx);
    assert_eq!(wide.size, size(px(1000.), px(420.)));
    let stored_wide = stored_shape(cx, PreviewLayout::Right);
    assert_eq!(stored_last_layout(cx), Some(PreviewLayout::Right));

    cx.simulate_resize(size(px(1000.), px(800.)));
    draw(cx);
    let narrow = surface_bounds(cx);
    assert_eq!(narrow.size.width, px(540.));
    let edge = point(narrow.right() - px(1.), narrow.center().y);
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        edge + point(px(60.), px(0.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        edge + point(px(60.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    draw(cx);
    assert_eq!(surface_bounds(cx).size.width, px(600.));
    draw(cx);
    assert_eq!(
        surface_bounds(cx).size.width,
        px(600.),
        "the narrow resize does not jump back"
    );

    let stored_after = stored_shape(cx, PreviewLayout::Right);
    assert_eq!(stored_after.width, stored_wide.width);
    assert_eq!(stored_after.height, stored_wide.height);
    assert_eq!(stored_after.preview_size, stored_wide.preview_size);
    assert_eq!(stored_last_layout(cx), Some(PreviewLayout::Right));

    cx.simulate_resize(size(px(1920.), px(800.)));
    draw(cx);
    assert_eq!(
        surface_bounds(cx).size,
        wide.size,
        "the wide layout keeps the size the user stored"
    );
}

#[gpui::test]
async fn max_height_below_the_default_minimum_limits_a_plain_picker(cx: &mut TestAppContext) {
    init_test(cx);
    let (_picker, cx) = build_hosted_picker(cx, |window, cx| {
        Picker::uniform_list(TestDelegate::new(40), window, cx)
            .max_height(RelativeHeight::pixels(px(264.)))
    });
    draw(cx);
    assert_eq!(surface_bounds(cx).size.height, px(306.));
}

#[derive(Clone, Copy)]
enum Handle {
    Left,
    Right,
    Bottom,
    LeftCorner,
    RightCorner,
    Middle,
}

fn modify_shape(
    picker: &gpui::Entity<Picker<TestDelegate>>,
    layout: PreviewLayout,
    handle: Handle,
    cx: &mut VisualTestContext,
) {
    picker.update(cx, |picker, _| {
        let mut centered = picker.default_shape_for_layout(layout);
        let (width, height, preview) = match handle {
            Handle::Left | Handle::Right => (true, false, true),
            Handle::Bottom => (false, true, true),
            Handle::LeftCorner | Handle::RightCorner => (true, true, true),
            Handle::Middle => (false, false, true),
        };
        if width {
            centered.width = centered.width + RelativeWidth::pixels(px(30.));
        }
        if height {
            centered.height = centered.height + RelativeHeight::pixels(px(30.));
        }
        if preview {
            centered.preview_size = PreviewSize::Pixels(px(150.));
        }
        picker.shape = Shape::HorizontallyCentered(centered);
    });
    draw(cx);
}

fn handle_position(
    handle: Handle,
    layout: PreviewLayout,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    let surface = surface_bounds(cx);
    let preview = cx.debug_bounds("picker_preview").expect("preview is drawn");
    match handle {
        Handle::Left => point(surface.left() + px(1.), surface.center().y),
        Handle::Right => point(surface.right() - px(1.), surface.center().y),
        Handle::Bottom => point(surface.center().x, surface.bottom() - px(1.)),
        Handle::LeftCorner => point(surface.left() + px(1.), surface.bottom() - px(1.)),
        Handle::RightCorner => point(surface.right() - px(1.), surface.bottom() - px(1.)),
        Handle::Middle => match layout {
            PreviewLayout::Right => point(preview.left() + px(1.), surface.center().y),
            PreviewLayout::Below => point(surface.center().x, preview.top() + px(1.)),
            PreviewLayout::Hidden => unreachable!("the layout has a preview"),
        },
    }
}

fn default_position(
    picker: &Picker<TestDelegate>,
    layout: PreviewLayout,
    window: &Window,
) -> PositionAndShape {
    let centered: Centered = picker.default_shape_for_layout(layout);
    Shape::HorizontallyCentered(centered).clamped_position_and_size(
        Some(layout),
        &picker.size_bounds,
        window,
    )
}

#[gpui::test]
async fn a_double_click_on_each_handle_restores_the_rendered_layout_default(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let (picker, cx) = build_picker(cx, 8);
    for layout in [PreviewLayout::Right, PreviewLayout::Below] {
        for handle in [
            Handle::Left,
            Handle::Right,
            Handle::Bottom,
            Handle::LeftCorner,
            Handle::RightCorner,
            Handle::Middle,
        ] {
            set_layout(&picker, layout, cx);
            modify_shape(&picker, layout, handle, cx);
            let position = handle_position(handle, layout, cx);
            double_click(cx, position);

            let (actual, expected) = picker.update_in(cx, |picker, window, _| {
                let actual = match picker.shape {
                    Shape::Resizing(position) => position,
                    Shape::HorizontallyCentered(_) => {
                        panic!("the double click resizes the picker")
                    }
                };
                (actual, default_position(picker, layout, window))
            });
            assert_eq!(actual.left, expected.left);
            assert_eq!(actual.right, expected.right);
            assert_eq!(actual.top, expected.top);
            assert_eq!(actual.bottom, expected.bottom);
            assert_eq!(actual.preview, expected.preview);
        }
    }
}
