use crate::util::{
    FluentBuilder, ceil_to_device_pixel, floor_to_device_pixel, round_half_toward_zero,
    round_half_toward_zero_f64, round_stroke_to_device_pixel, round_to_device_pixel,
};
use crate::{
    AppLifecyclePhase, Autocapitalize, Bounds, ClickEvent, DisplayId, FrameRequestSource,
    KeyboardButton, KeyboardClickEvent, Modifiers, MouseButton, MouseClickEvent, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, NavigationDirection, OngoingScroll, PinchEvent, Pixels,
    PlatformFrameSignal, PlatformInputHandler, Point, RequestFrameOptions, ScrollDelta,
    ScrollWheelEvent, TestAppContext, TextInputAction, TextInputConfiguration, Tiling,
    TouchClickEvent, TouchPhase, UTF16Selection, WindowButton, WindowControls, WindowInsets,
    WindowVisibility, point, px, size,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected {expected}, got {actual}"
    );
}

fn pixels_delta(x: f32, y: f32) -> ScrollDelta {
    ScrollDelta::Pixels(point(px(x), px(y)))
}

fn lines_delta(x: f32, y: f32) -> ScrollDelta {
    ScrollDelta::Lines(point(x, y))
}

fn assert_delta_eq(actual: ScrollDelta, expected: ScrollDelta) {
    match (actual, expected) {
        (ScrollDelta::Pixels(actual), ScrollDelta::Pixels(expected)) => {
            assert_eq!(actual, expected)
        }
        (ScrollDelta::Lines(actual), ScrollDelta::Lines(expected)) => {
            close(actual.x, expected.x);
            close(actual.y, expected.y);
        }
        (actual, expected) => panic!("delta variant mismatch: {actual:?} vs {expected:?}"),
    }
}

fn bounds_at_y(y: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(0.0), px(y)), size(px(10.0), px(10.0)))
}

macro_rules! scroll_precise_tests {
    ($($name:ident: $delta:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!($delta.precise(), $expected);
        })*
    };
}

macro_rules! pixel_delta_tests {
    ($($name:ident: $delta:expr, $line_height:expr => ($x:expr, $y:expr);)*) => {
        $(#[test]
        fn $name() {
            let delta = $delta.pixel_delta(px($line_height));
            assert_eq!(delta, point(px($x), px($y)));
        })*
    };
}

macro_rules! coalesce_tests {
    ($($name:ident: $a:expr, $b:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let actual = ($a).coalesce($b);
            assert_delta_eq(actual, $expected);
        })*
    };
}

macro_rules! ongoing_scroll_phase_tests {
    ($($name:ident: phase $phase:ident, ($x:expr, $y:expr) => ($ex:expr, $ey:expr);)*) => {
        $(#[test]
        fn $name() {
            let mut scroll = OngoingScroll::default();
            let mut delta = point(px($x), px($y));
            scroll.filter(&mut delta, TouchPhase::$phase);
            assert_eq!(delta, point(px($ex), px($ey)));
        })*
    };
}

macro_rules! button_focus_tests {
    ($($name:ident: $button:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let down = MouseDownEvent {
                button: $button,
                ..Default::default()
            };
            let up = MouseUpEvent {
                button: $button,
                ..Default::default()
            };
            assert_eq!(down.is_focusing(), $expected);
            assert_eq!(up.is_focusing(), $expected);
        })*
    };
}

macro_rules! window_visibility_tests {
    ($($name:ident: $visibility:expr => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!($visibility.is_visible(), $expected);
        })*
    };
}

scroll_precise_tests! {
    scroll_precise_pixels_true: ScrollDelta::Pixels(point(px(1.0), px(2.0))) => true;
    scroll_precise_lines_false: ScrollDelta::Lines(point(1.0, 2.0)) => false;
    scroll_precise_default_is_lines: ScrollDelta::default() => false;
}

pixel_delta_tests! {
    pixel_delta_pixels_ignores_line_height: pixels_delta(10.0, -20.0), 99.0 => (10.0, -20.0);
    pixel_delta_pixels_zero: pixels_delta(0.0, 0.0), 16.0 => (0.0, 0.0);
    pixel_delta_lines_multiplies_x_and_y: lines_delta(1.0, -2.0), 16.0 => (16.0, -32.0);
    pixel_delta_lines_fraction: lines_delta(0.5, 0.25), 16.0 => (8.0, 4.0);
    pixel_delta_lines_zero: lines_delta(0.0, 0.0), 20.0 => (0.0, 0.0);
    pixel_delta_lines_negative_line_height: lines_delta(1.0, -1.0), -10.0 => (-10.0, 10.0);
}

coalesce_tests! {
    coalesce_pixels_same_positive: pixels_delta(1.0, 2.0), pixels_delta(3.0, 4.0) => pixels_delta(4.0, 6.0);
    coalesce_pixels_same_negative: pixels_delta(-1.0, -2.0), pixels_delta(-3.0, -4.0) => pixels_delta(-4.0, -6.0);
    coalesce_pixels_opposite_x: pixels_delta(1.0, 2.0), pixels_delta(-3.0, 4.0) => pixels_delta(-3.0, 6.0);
    coalesce_pixels_opposite_y: pixels_delta(1.0, 2.0), pixels_delta(3.0, -4.0) => pixels_delta(4.0, -4.0);
    coalesce_pixels_zero_first: pixels_delta(0.0, 0.0), pixels_delta(5.0, 6.0) => pixels_delta(5.0, 6.0);
    coalesce_pixels_zero_second: pixels_delta(5.0, 6.0), pixels_delta(0.0, 0.0) => pixels_delta(5.0, 6.0);
    coalesce_lines_same_positive: lines_delta(1.0, 2.0), lines_delta(3.0, 4.0) => lines_delta(4.0, 6.0);
    coalesce_lines_same_negative: lines_delta(-1.0, -2.0), lines_delta(-3.0, -4.0) => lines_delta(-4.0, -6.0);
    coalesce_lines_opposite_x: lines_delta(1.0, 2.0), lines_delta(-3.0, 4.0) => lines_delta(-3.0, 6.0);
    coalesce_lines_opposite_y: lines_delta(1.0, 2.0), lines_delta(3.0, -4.0) => lines_delta(4.0, -4.0);
    coalesce_mixed_pixels_then_lines: pixels_delta(1.0, 2.0), lines_delta(3.0, 4.0) => lines_delta(3.0, 4.0);
    coalesce_mixed_lines_then_pixels: lines_delta(1.0, 2.0), pixels_delta(3.0, 4.0) => pixels_delta(3.0, 4.0);
}

#[test]
fn scroll_delta_default_is_zero_lines() {
    let delta = ScrollDelta::default();
    assert!(!delta.precise());
    assert_delta_eq(delta, lines_delta(0.0, 0.0));
}

#[test]
fn scroll_delta_is_copy() {
    let delta = pixels_delta(1.0, 2.0);
    let copy = delta;
    assert_delta_eq(delta, copy);
}

#[test]
fn scroll_wheel_event_derefs_modifiers() {
    let event = ScrollWheelEvent {
        modifiers: Modifiers::shift() | Modifiers::alt(),
        ..Default::default()
    };
    assert!(event.shift);
    assert!(event.alt);
    assert!(!event.control);
    assert!(!event.platform);
}

#[test]
fn scroll_wheel_event_default_fields() {
    let event = ScrollWheelEvent::default();
    assert_eq!(event.position, point(px(0.0), px(0.0)));
    assert_delta_eq(event.delta, lines_delta(0.0, 0.0));
    assert_eq!(event.touch_phase, TouchPhase::Moved);
    assert_eq!(event.modifiers, Modifiers::none());
}

#[test]
fn pinch_event_derefs_modifiers() {
    let event = PinchEvent {
        modifiers: Modifiers::control(),
        ..Default::default()
    };
    assert!(event.control);
    assert!(!event.shift);
}

#[test]
fn mouse_move_event_dragging_only_for_left_button() {
    let none = MouseMoveEvent::default();
    assert!(!none.dragging());
    let right = MouseMoveEvent {
        pressed_button: Some(MouseButton::Right),
        ..Default::default()
    };
    assert!(!right.dragging());
    let left = MouseMoveEvent {
        pressed_button: Some(MouseButton::Left),
        ..Default::default()
    };
    assert!(left.dragging());
}

button_focus_tests! {
    mouse_focus_left: MouseButton::Left => true;
    mouse_focus_right: MouseButton::Right => false;
    mouse_focus_middle: MouseButton::Middle => false;
    mouse_focus_navigate_back: MouseButton::Navigate(NavigationDirection::Back) => false;
    mouse_focus_navigate_forward: MouseButton::Navigate(NavigationDirection::Forward) => false;
}

#[test]
fn mouse_button_all_lists_every_button() {
    let all = MouseButton::all();
    assert_eq!(all.len(), 5);
    assert!(all.contains(&MouseButton::Left));
    assert!(all.contains(&MouseButton::Right));
    assert!(all.contains(&MouseButton::Middle));
    assert!(all.contains(&MouseButton::Navigate(NavigationDirection::Back)));
    assert!(all.contains(&MouseButton::Navigate(NavigationDirection::Forward)));
}

#[test]
fn mouse_button_default_is_left() {
    assert_eq!(MouseButton::default(), MouseButton::Left);
    assert_eq!(NavigationDirection::default(), NavigationDirection::Back);
}

#[test]
fn click_event_default_is_keyboard_click() {
    let click = ClickEvent::default();
    assert!(click.is_keyboard());
    assert_eq!(click.modifiers(), Modifiers::none());
    assert_eq!(click.mouse_position(), None);
    assert_eq!(click.click_count(), 1);
    assert!(click.standard_click());
    assert!(!click.is_right_click());
    assert!(!click.is_middle_click());
    assert!(!click.is_secondary());
    assert!(!click.first_focus());
}

#[test]
fn click_event_keyboard_position_is_bounds_bottom_left() {
    let click = ClickEvent::Keyboard(KeyboardClickEvent {
        button: KeyboardButton::Space,
        bounds: Bounds::new(point(px(10.0), px(20.0)), size(px(30.0), px(40.0))),
    });
    assert_eq!(click.position(), point(px(10.0), px(60.0)));
    assert_eq!(click.mouse_position(), None);
    assert!(click.is_keyboard());
    assert_eq!(click.modifiers(), Modifiers::none());
    assert!(!click.first_focus());
}

fn mouse_click_event(
    down_button: MouseButton,
    up_button: MouseButton,
    first_mouse: bool,
    up_position: Point<Pixels>,
    up_modifiers: Modifiers,
    click_count: usize,
) -> ClickEvent {
    ClickEvent::Mouse(MouseClickEvent {
        down: MouseDownEvent {
            button: down_button,
            position: point(px(1.0), px(2.0)),
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse,
        },
        up: MouseUpEvent {
            button: up_button,
            position: up_position,
            modifiers: up_modifiers,
            click_count,
        },
    })
}

#[test]
fn click_event_mouse_left_click_properties() {
    let click = mouse_click_event(
        MouseButton::Left,
        MouseButton::Left,
        false,
        point(px(15.0), px(25.0)),
        Modifiers::shift(),
        2,
    );
    assert!(!click.is_keyboard());
    assert_eq!(click.modifiers(), Modifiers::shift());
    assert_eq!(click.position(), point(px(15.0), px(25.0)));
    assert_eq!(click.mouse_position(), Some(point(px(15.0), px(25.0))));
    assert!(click.standard_click());
    assert!(!click.is_right_click());
    assert!(!click.is_middle_click());
    assert!(!click.is_secondary());
    assert!(!click.first_focus());
    assert_eq!(click.click_count(), 2);
}

#[test]
fn click_event_mouse_first_focus_is_reported() {
    let click = mouse_click_event(
        MouseButton::Left,
        MouseButton::Left,
        true,
        point(px(5.0), px(6.0)),
        Modifiers::none(),
        1,
    );
    assert!(click.first_focus());
}

#[test]
fn click_event_right_click_is_secondary_and_not_standard() {
    let click = mouse_click_event(
        MouseButton::Right,
        MouseButton::Right,
        false,
        point(px(7.0), px(8.0)),
        Modifiers::alt(),
        1,
    );
    assert!(click.is_right_click());
    assert!(!click.is_middle_click());
    assert!(click.is_secondary());
    assert!(!click.standard_click());
    assert_eq!(click.modifiers(), Modifiers::alt());
}

#[test]
fn click_event_middle_click_is_not_secondary() {
    let click = mouse_click_event(
        MouseButton::Middle,
        MouseButton::Middle,
        false,
        point(px(3.0), px(4.0)),
        Modifiers::none(),
        1,
    );
    assert!(click.is_middle_click());
    assert!(!click.is_right_click());
    assert!(!click.is_secondary());
    assert!(!click.standard_click());
}

#[test]
fn click_event_mismatched_buttons_are_not_right_or_standard() {
    let click = mouse_click_event(
        MouseButton::Left,
        MouseButton::Right,
        false,
        point(px(3.0), px(4.0)),
        Modifiers::none(),
        1,
    );
    assert!(!click.is_right_click());
    assert!(!click.is_secondary());
    assert!(!click.standard_click());
}

#[test]
fn click_event_touch_tap_properties() {
    let click = ClickEvent::Touch(TouchClickEvent {
        position: point(px(40.0), px(50.0)),
        tap_count: 2,
        long_press: false,
    });
    assert!(!click.is_keyboard());
    assert_eq!(click.modifiers(), Modifiers::none());
    assert_eq!(click.position(), point(px(40.0), px(50.0)));
    assert_eq!(click.mouse_position(), None);
    assert!(click.standard_click());
    assert!(!click.is_secondary());
    assert!(!click.first_focus());
    assert_eq!(click.click_count(), 2);
    assert!(!click.is_right_click());
    assert!(!click.is_middle_click());
}

#[test]
fn click_event_touch_long_press_is_secondary() {
    let click = ClickEvent::Touch(TouchClickEvent {
        position: point(px(40.0), px(50.0)),
        tap_count: 1,
        long_press: true,
    });
    assert!(!click.standard_click());
    assert!(click.is_secondary());
    assert_eq!(click.click_count(), 1);
}

#[test]
fn click_event_touch_reports_no_modifiers() {
    let click = ClickEvent::Touch(TouchClickEvent {
        position: point(px(1.0), px(1.0)),
        tap_count: 1,
        long_press: false,
    });
    assert_eq!(click.modifiers(), Modifiers::none());
}

#[test]
fn click_event_mouse_position_uses_mouse_up_position() {
    let click = ClickEvent::Mouse(MouseClickEvent {
        down: MouseDownEvent {
            position: point(px(100.0), px(200.0)),
            ..Default::default()
        },
        up: MouseUpEvent {
            position: point(px(10.0), px(20.0)),
            ..Default::default()
        },
    });
    assert_eq!(click.position(), point(px(10.0), px(20.0)));
    assert_eq!(click.mouse_position(), Some(point(px(10.0), px(20.0))));
}

ongoing_scroll_phase_tests! {
    ongoing_started_vertical_locks_x: phase Started, (5.0, 10.0) => (0.0, 10.0);
    ongoing_started_horizontal_locks_y: phase Started, (10.0, 5.0) => (10.0, 0.0);
    ongoing_started_equal_locks_vertical: phase Started, (5.0, 5.0) => (0.0, 5.0);
    ongoing_started_zero_x_locks_vertical: phase Started, (0.0, 4.0) => (0.0, 4.0);
    ongoing_started_zero_y_locks_horizontal: phase Started, (4.0, 0.0) => (4.0, 0.0);
    ongoing_started_negative_vertical: phase Started, (-5.0, -10.0) => (0.0, -10.0);
    ongoing_started_negative_horizontal: phase Started, (-10.0, -5.0) => (-10.0, 0.0);
    ongoing_started_negative_mixed_vertical: phase Started, (3.0, -9.0) => (0.0, -9.0);
    ongoing_started_negative_mixed_horizontal: phase Started, (-9.0, 3.0) => (-9.0, 0.0);
    ongoing_started_large_vertical: phase Started, (100.0, 100.1) => (0.0, 100.1);
    ongoing_started_large_horizontal: phase Started, (100.1, 100.0) => (100.1, 0.0);
    ongoing_started_moved_phase_starts_new_gesture: phase Moved, (7.0, 3.0) => (7.0, 0.0);
}

#[test]
fn ongoing_scroll_started_zero_delta_leaves_delta_unchanged() {
    let mut scroll = OngoingScroll::default();
    let mut delta = point(px(0.0), px(0.0));
    scroll.filter(&mut delta, TouchPhase::Started);
    assert_eq!(delta, point(px(0.0), px(0.0)));
}

#[test]
fn ongoing_scroll_moved_zero_delta_leaves_delta_unchanged() {
    let mut scroll = OngoingScroll::default();
    let mut delta = point(px(0.0), px(0.0));
    scroll.filter(&mut delta, TouchPhase::Moved);
    assert_eq!(delta, point(px(0.0), px(0.0)));
}

#[test]
fn ongoing_scroll_ended_leaves_delta_unchanged_and_resets() {
    let mut scroll = OngoingScroll::default();
    let mut first = point(px(5.0), px(10.0));
    scroll.filter(&mut first, TouchPhase::Started);
    let mut ended = point(px(20.0), px(5.0));
    scroll.filter(&mut ended, TouchPhase::Ended);
    assert_eq!(ended, point(px(20.0), px(5.0)));
    let mut after_reset = point(px(20.0), px(5.0));
    scroll.filter(&mut after_reset, TouchPhase::Moved);
    assert_eq!(after_reset, point(px(20.0), px(0.0)));
}

#[test]
fn ongoing_scroll_cancelled_leaves_delta_unchanged_and_resets() {
    let mut scroll = OngoingScroll::default();
    let mut first = point(px(10.0), px(5.0));
    scroll.filter(&mut first, TouchPhase::Started);
    let mut cancelled = point(px(5.0), px(10.0));
    scroll.filter(&mut cancelled, TouchPhase::Cancelled);
    assert_eq!(cancelled, point(px(5.0), px(10.0)));
    let mut after_reset = point(px(5.0), px(10.0));
    scroll.filter(&mut after_reset, TouchPhase::Moved);
    assert_eq!(after_reset, point(px(0.0), px(10.0)));
}

#[test]
fn click_event_mouse_modifiers_come_from_mouse_up() {
    let click = ClickEvent::Mouse(MouseClickEvent {
        down: MouseDownEvent {
            modifiers: Modifiers::shift(),
            ..Default::default()
        },
        up: MouseUpEvent {
            modifiers: Modifiers::control(),
            ..Default::default()
        },
    });
    assert_eq!(click.modifiers(), Modifiers::control());
}

#[test]
fn click_event_keyboard_button_default_is_enter() {
    assert_eq!(KeyboardButton::default(), KeyboardButton::Enter);
}

window_visibility_tests! {
    window_visibility_visible: WindowVisibility::Visible => true;
    window_visibility_hidden: WindowVisibility::Hidden => false;
}

#[test]
fn display_id_conversion_roundtrip() {
    let id = DisplayId::new(42);
    assert_eq!(u64::from(id), 42);
    assert_eq!(DisplayId::from(42u64), id);
}

#[test]
fn display_id_debug_format() {
    assert_eq!(format!("{:?}", DisplayId::new(7)), "DisplayId(7)");
}

#[test]
fn display_id_equality_and_hash() {
    use std::collections::HashSet;
    let mut set = HashSet::new();
    set.insert(DisplayId::new(1));
    set.insert(DisplayId::new(2));
    set.insert(DisplayId::new(1));
    assert_eq!(set.len(), 2);
    assert!(set.contains(&DisplayId::new(2)));
    assert!(!set.contains(&DisplayId::new(3)));
}

#[test]
fn window_controls_default_supports_all_controls() {
    let controls = WindowControls::default();
    assert!(controls.fullscreen);
    assert!(controls.maximize);
    assert!(controls.minimize);
    assert!(controls.window_menu);
}

#[test]
fn window_controls_can_disable_individual_capabilities() {
    let controls = WindowControls {
        fullscreen: false,
        maximize: true,
        minimize: false,
        window_menu: false,
    };
    assert!(!controls.fullscreen);
    assert!(controls.maximize);
    assert!(!controls.minimize);
    assert!(!controls.window_menu);
}

#[test]
fn window_button_ids_are_stable() {
    assert_eq!(WindowButton::Minimize.id(), "minimize");
    assert_eq!(WindowButton::Maximize.id(), "maximize");
    assert_eq!(WindowButton::Close.id(), "close");
}

#[test]
fn tiling_tiled_sets_all_edges() {
    let tiling = Tiling::tiled();
    assert!(tiling.top);
    assert!(tiling.left);
    assert!(tiling.right);
    assert!(tiling.bottom);
    assert!(tiling.is_tiled());
}

#[test]
fn tiling_default_is_untiled() {
    let tiling = Tiling::default();
    assert!(!tiling.top);
    assert!(!tiling.left);
    assert!(!tiling.right);
    assert!(!tiling.bottom);
    assert!(!tiling.is_tiled());
}

#[test]
fn tiling_any_single_edge_counts_as_tiled() {
    for tiling in [
        Tiling {
            top: true,
            ..Default::default()
        },
        Tiling {
            left: true,
            ..Default::default()
        },
        Tiling {
            right: true,
            ..Default::default()
        },
        Tiling {
            bottom: true,
            ..Default::default()
        },
    ] {
        assert!(tiling.is_tiled());
    }
}

#[test]
fn window_insets_default_is_zero() {
    let insets = WindowInsets::default();
    assert_eq!(insets.safe_area, crate::Edges::all(px(0.0)));
    assert_eq!(insets.ime, crate::Edges::all(px(0.0)));
    assert_eq!(insets.effective(), crate::Edges::all(px(0.0)));
}

fn edges(top: f32, right: f32, bottom: f32, left: f32) -> crate::Edges<Pixels> {
    crate::Edges {
        top: px(top),
        right: px(right),
        bottom: px(bottom),
        left: px(left),
    }
}

#[test]
fn window_insets_effective_takes_safe_area_when_larger() {
    let insets = WindowInsets {
        safe_area: edges(10.0, 0.0, 5.0, 0.0),
        ime: edges(2.0, 0.0, 7.0, 0.0),
    };
    assert_eq!(insets.effective(), edges(10.0, 0.0, 7.0, 0.0));
}

#[test]
fn window_insets_effective_takes_ime_when_larger() {
    let insets = WindowInsets {
        safe_area: edges(2.0, 0.0, 7.0, 0.0),
        ime: edges(10.0, 0.0, 5.0, 0.0),
    };
    assert_eq!(insets.effective(), edges(10.0, 0.0, 7.0, 0.0));
}

#[test]
fn window_insets_effective_compares_every_edge_independently() {
    let insets = WindowInsets {
        safe_area: edges(1.0, 9.0, 3.0, 7.0),
        ime: edges(8.0, 2.0, 6.0, 4.0),
    };
    assert_eq!(insets.effective(), edges(8.0, 9.0, 6.0, 7.0));
}

#[test]
fn text_input_configuration_default_disables_assistance() {
    let config = TextInputConfiguration::default();
    assert!(!config.autocorrect);
    assert!(!config.suggestions);
    assert_eq!(config.autocapitalize, Autocapitalize::None);
    assert_eq!(config.input_action, TextInputAction::Unspecified);
}

#[test]
fn text_input_configuration_supports_full_construction() {
    let config = TextInputConfiguration {
        autocorrect: true,
        autocapitalize: Autocapitalize::Sentences,
        suggestions: true,
        input_action: TextInputAction::Search,
    };
    assert!(config.autocorrect);
    assert!(config.suggestions);
    assert_eq!(config.autocapitalize, Autocapitalize::Sentences);
    assert_eq!(config.input_action, TextInputAction::Search);
    assert_ne!(config, TextInputConfiguration::default());
}

#[test]
fn autocapitalize_variants_are_distinct() {
    let variants = [
        Autocapitalize::None,
        Autocapitalize::Words,
        Autocapitalize::Sentences,
        Autocapitalize::Characters,
    ];
    for (index, a) in variants.iter().enumerate() {
        for (other_index, b) in variants.iter().enumerate() {
            assert_eq!(a == b, index == other_index);
        }
    }
}

#[test]
fn text_input_action_variants_are_distinct() {
    let variants = [
        TextInputAction::Unspecified,
        TextInputAction::Enter,
        TextInputAction::Done,
        TextInputAction::Go,
        TextInputAction::Next,
        TextInputAction::Previous,
        TextInputAction::Search,
        TextInputAction::Send,
    ];
    for (index, a) in variants.iter().enumerate() {
        for (other_index, b) in variants.iter().enumerate() {
            assert_eq!(a == b, index == other_index);
        }
    }
}

#[test]
fn frame_request_options_default_has_no_presentation_or_signal() {
    let options = RequestFrameOptions::default();
    assert!(!options.require_presentation);
    assert!(!options.force_render);
    assert_eq!(options.signal_at, None);
    assert_eq!(options.signal_source, FrameRequestSource::NativeCallback);
}

#[test]
fn frame_signal_empty_take_returns_none() {
    let signal = PlatformFrameSignal::new();
    assert!(signal.take().is_none());
}

#[test]
fn frame_signal_record_then_take_depends_on_profiler_feature() {
    let signal = PlatformFrameSignal::new();
    let now = scheduler::Instant::now();
    signal.record(now, FrameRequestSource::LocalSchedule);
    let taken = signal.take();
    if cfg!(feature = "profiler") {
        let (at, source) = taken.unwrap();
        assert_eq!(source, FrameRequestSource::LocalSchedule);
        assert!(at <= scheduler::Instant::now());
    } else {
        assert!(taken.is_none());
    }
    assert!(signal.take().is_none());
}

#[test]
fn frame_signal_capture_matches_profiler_feature() {
    let captured = PlatformFrameSignal::capture(|| scheduler::Instant::now());
    assert_eq!(captured.is_some(), cfg!(feature = "profiler"));
}

#[test]
fn ime_candidate_bounds_without_marked_range_uses_selection_end() {
    let selection = UTF16Selection {
        range: 2..5,
        reversed: false,
    };
    let mut requested = None;
    let expected = bounds_at_y(7.0);
    let result = PlatformInputHandler::compute_ime_candidate_bounds(None, &selection, |range| {
        requested = Some(range);
        Some(expected)
    });
    assert_eq!(requested, Some(5..5));
    assert_eq!(result, Some(expected));
}

#[test]
fn ime_candidate_bounds_without_marked_range_reversed_uses_selection_start() {
    let selection = UTF16Selection {
        range: 2..5,
        reversed: true,
    };
    let mut requested = None;
    let expected = bounds_at_y(3.0);
    let result = PlatformInputHandler::compute_ime_candidate_bounds(None, &selection, |range| {
        requested = Some(range);
        Some(expected)
    });
    assert_eq!(requested, Some(2..2));
    assert_eq!(result, Some(expected));
}

#[test]
fn ime_candidate_bounds_without_marked_range_propagates_none() {
    let selection = UTF16Selection {
        range: 0..0,
        reversed: false,
    };
    let result = PlatformInputHandler::compute_ime_candidate_bounds(None, &selection, |_| None);
    assert_eq!(result, None);
}

#[test]
fn ime_candidate_bounds_marked_range_uses_marked_start_when_no_line_break() {
    let selection = UTF16Selection {
        range: 2..6,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let expected = bounds_at_y(0.0);
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(2..6), &selection, |range| {
            requests.push(range);
            Some(expected)
        });
    assert_eq!(requests.last(), Some(&(2..2)));
    assert_eq!(result, Some(expected));
}

#[test]
fn ime_candidate_bounds_marked_range_breaks_when_y_changes() {
    let selection = UTF16Selection {
        range: 2..6,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(2..6), &selection, |range| {
            requests.push(range.clone());
            let y = if range.start <= 4 { 10.0 } else { 0.0 };
            Some(bounds_at_y(y))
        });
    assert_eq!(requests.last(), Some(&(5..5)));
    assert_eq!(result.map(|bounds| bounds.origin.y), Some(px(0.0)));
}

#[test]
fn ime_candidate_bounds_marked_range_caret_bounds_none_skips_scan() {
    let selection = UTF16Selection {
        range: 2..6,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let expected = bounds_at_y(6.0);
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(2..6), &selection, |range| {
            requests.push(range.clone());
            if range.start == 6 {
                None
            } else if range.start == 2 {
                Some(expected)
            } else {
                Some(bounds_at_y(0.0))
            }
        });
    assert_eq!(requests, vec![6..6, 2..2]);
    assert_eq!(result, Some(expected));
}

#[test]
fn ime_candidate_bounds_marked_range_empty_marked_range() {
    let selection = UTF16Selection {
        range: 0..0,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let expected = bounds_at_y(1.0);
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(0..0), &selection, |range| {
            requests.push(range);
            Some(expected)
        });
    assert_eq!(requests, vec![0..0, 0..0]);
    assert_eq!(result, Some(expected));
}

#[test]
fn ime_candidate_bounds_marked_range_uses_selection_end_even_when_reversed() {
    let selection = UTF16Selection {
        range: 2..8,
        reversed: true,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(3..8), &selection, |range| {
            requests.push(range.clone());
            Some(bounds_at_y(if range.start <= 5 { 20.0 } else { 0.0 }))
        });
    assert_eq!(requests.first(), Some(&(8..8)));
    assert_eq!(requests.last(), Some(&(6..6)));
    assert_eq!(result.map(|bounds| bounds.origin.y), Some(px(0.0)));
}

#[test]
fn ime_candidate_bounds_y_difference_of_exact_threshold_does_not_break() {
    let selection = UTF16Selection {
        range: 2..6,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(2..6), &selection, |range| {
            requests.push(range.clone());
            let y = if range.start <= 4 { 0.1 } else { 0.0 };
            Some(bounds_at_y(y))
        });
    assert_eq!(requests.last(), Some(&(2..2)));
    assert_eq!(result.map(|bounds| bounds.origin.y), Some(px(0.1)));
}

#[test]
fn ime_candidate_bounds_y_difference_above_threshold_breaks() {
    let selection = UTF16Selection {
        range: 2..6,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    PlatformInputHandler::compute_ime_candidate_bounds(Some(2..6), &selection, |range| {
        requests.push(range.clone());
        let y = if range.start <= 4 { 0.2 } else { 0.0 };
        Some(bounds_at_y(y))
    });
    assert_eq!(requests.last(), Some(&(5..5)));
}

#[test]
fn ime_candidate_bounds_x_only_change_does_not_break_line() {
    let selection = UTF16Selection {
        range: 2..6,
        reversed: false,
    };
    let mut requests: Vec<Range<usize>> = Vec::new();
    let result =
        PlatformInputHandler::compute_ime_candidate_bounds(Some(2..6), &selection, |range| {
            requests.push(range.clone());
            Some(Bounds::new(
                point(px(if range.start <= 4 { 100.0 } else { 0.0 }), px(3.0)),
                size(px(10.0), px(10.0)),
            ))
        });
    assert_eq!(requests.last(), Some(&(2..2)));
    assert_eq!(result.map(|bounds| bounds.origin.y), Some(px(3.0)));
}

#[test]
fn gamma_correction_zero_gamma_matches_gamma_one() {
    let zero = crate::get_gamma_correction_ratios(0.0);
    let one = crate::get_gamma_correction_ratios(1.0);
    assert_eq!(zero, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(zero, one);
}

fn gamma_expected(gamma_bits: usize) -> [f32; 4] {
    const TABLE: [[f32; 4]; 13] = [
        [0.0000 / 4.0, 0.0000 / 4.0, 0.0000 / 4.0, 0.0000 / 4.0],
        [0.0166 / 4.0, -0.0807 / 4.0, 0.2227 / 4.0, -0.0751 / 4.0],
        [0.0350 / 4.0, -0.1760 / 4.0, 0.4325 / 4.0, -0.1370 / 4.0],
        [0.0543 / 4.0, -0.2821 / 4.0, 0.6302 / 4.0, -0.1876 / 4.0],
        [0.0739 / 4.0, -0.3963 / 4.0, 0.8167 / 4.0, -0.2287 / 4.0],
        [0.0933 / 4.0, -0.5161 / 4.0, 0.9926 / 4.0, -0.2616 / 4.0],
        [0.1121 / 4.0, -0.6395 / 4.0, 1.1588 / 4.0, -0.2877 / 4.0],
        [0.1300 / 4.0, -0.7649 / 4.0, 1.3159 / 4.0, -0.3080 / 4.0],
        [0.1469 / 4.0, -0.8911 / 4.0, 1.4644 / 4.0, -0.3234 / 4.0],
        [0.1627 / 4.0, -1.0170 / 4.0, 1.6051 / 4.0, -0.3347 / 4.0],
        [0.1773 / 4.0, -1.1420 / 4.0, 1.7385 / 4.0, -0.3426 / 4.0],
        [0.1908 / 4.0, -1.2652 / 4.0, 1.8650 / 4.0, -0.3476 / 4.0],
        [0.2031 / 4.0, -1.3864 / 4.0, 1.9851 / 4.0, -0.3501 / 4.0],
    ];
    let norm13 = (65536.0 / (255.0 * 255.0) * 4.0) as f32;
    let norm24 = (256.0 / 255.0 * 4.0) as f32;
    let ratios = TABLE[gamma_bits];
    [
        ratios[0] * norm13,
        ratios[1] * norm24,
        ratios[2] * norm13,
        ratios[3] * norm24,
    ]
}

#[test]
fn gamma_correction_matches_table_at_1_5() {
    let actual = crate::get_gamma_correction_ratios(1.5);
    let expected = gamma_expected(5);
    for index in 0..4 {
        assert!((actual[index] - expected[index]).abs() < 1e-5);
    }
}

#[test]
fn gamma_correction_matches_table_at_2_2() {
    let actual = crate::get_gamma_correction_ratios(2.2);
    let expected = gamma_expected(12);
    for index in 0..4 {
        assert!((actual[index] - expected[index]).abs() < 1e-5);
    }
}

#[test]
fn gamma_correction_clamps_high_values_to_2_2() {
    assert_eq!(
        crate::get_gamma_correction_ratios(5.0),
        crate::get_gamma_correction_ratios(2.2)
    );
    assert_eq!(
        crate::get_gamma_correction_ratios(100.0),
        crate::get_gamma_correction_ratios(2.2)
    );
}

#[test]
fn gamma_correction_clamps_low_values_to_1_0() {
    assert_eq!(
        crate::get_gamma_correction_ratios(-3.0),
        crate::get_gamma_correction_ratios(1.0)
    );
}

#[test]
fn gamma_correction_signs_match_expected_subpixel_correction() {
    let ratios = crate::get_gamma_correction_ratios(1.8);
    assert!(ratios[0] > 0.0);
    assert!(ratios[1] < 0.0);
    assert!(ratios[2] > 0.0);
    assert!(ratios[3] < 0.0);
    assert!(ratios[2] > ratios[0]);
}

#[test]
fn util_rounding_helpers_handle_negative_and_fractional_values() {
    assert_eq!(round_to_device_pixel(-1.4, 1.0), -1.0);
    assert_eq!(round_to_device_pixel(1.2, 2.0), 2.0);
    assert_eq!(round_to_device_pixel(-1.2, 2.0), -2.0);
    assert_eq!(floor_to_device_pixel(-0.3, 2.0), -1.0);
    assert_eq!(ceil_to_device_pixel(-0.3, 2.0), 0.0);
}

#[test]
fn util_stroke_rounding_clamps_nonzero_to_one_device_pixel() {
    assert_eq!(round_stroke_to_device_pixel(0.0, 3.0), 0.0);
    assert_eq!(round_stroke_to_device_pixel(0.1, 1.0), 1.0);
    assert_eq!(round_stroke_to_device_pixel(0.2, 0.5), 1.0);
    assert_eq!(round_stroke_to_device_pixel(2.0, 1.0), 2.0);
}

#[test]
fn util_round_half_toward_zero_handles_large_values() {
    assert_eq!(round_half_toward_zero(100.5), 100.0);
    assert_eq!(round_half_toward_zero(-100.5), -100.0);
    assert_eq!(round_half_toward_zero(100.5001), 101.0);
    assert_eq!(round_half_toward_zero(-100.5001), -101.0);
    assert_eq!(round_half_toward_zero_f64(100.5), 100.0);
    assert_eq!(round_half_toward_zero_f64(-0.5), 0.0);
}

struct TestBuilder(i32);

impl FluentBuilder for TestBuilder {}

#[test]
fn fluent_builder_map_applies_closure() {
    let value = TestBuilder(10).map(|value| value.0 + 5);
    assert_eq!(value, 15);
}

#[test]
fn fluent_builder_when_applies_only_for_true() {
    assert_eq!(
        TestBuilder(10)
            .when(true, |value| TestBuilder(value.0 + 1))
            .0,
        11
    );
    assert_eq!(
        TestBuilder(10)
            .when(false, |value| TestBuilder(value.0 + 1))
            .0,
        10
    );
}

#[test]
fn fluent_builder_when_evaluates_correct_branch() {
    assert_eq!(
        TestBuilder(10)
            .when_else(true, |v| TestBuilder(v.0 + 1), |v| TestBuilder(v.0 - 1))
            .0,
        11
    );
    assert_eq!(
        TestBuilder(10)
            .when_else(false, |v| TestBuilder(v.0 + 1), |v| TestBuilder(v.0 - 1))
            .0,
        9
    );
}

#[test]
fn fluent_builder_when_some_applies_value() {
    assert_eq!(
        TestBuilder(10)
            .when_some(Some(5), |value, extra| TestBuilder(value.0 + extra))
            .0,
        15
    );
    assert_eq!(
        TestBuilder(10)
            .when_some(None::<i32>, |value, extra| TestBuilder(value.0 + extra))
            .0,
        10
    );
}

#[test]
fn fluent_builder_when_none_applies_for_none() {
    assert_eq!(
        TestBuilder(10)
            .when_none(&None::<i32>, |value| TestBuilder(value.0 + 1))
            .0,
        11
    );
    assert_eq!(
        TestBuilder(10)
            .when_none(&Some(1), |value| TestBuilder(value.0 + 1))
            .0,
        10
    );
}

#[test]
fn fluent_builder_chains_operators() {
    let result = TestBuilder(0)
        .map(|value| TestBuilder(value.0 + 1))
        .when(true, |value| TestBuilder(value.0 * 3))
        .when(false, |value| TestBuilder(value.0 * 100))
        .when_some(Some(4), |value, extra| TestBuilder(value.0 + extra))
        .when_none(&None::<i32>, |value| TestBuilder(value.0 + 10));
    assert_eq!(result.0, 17);
}

#[test]
fn app_lifecycle_phase_equality_and_hash() {
    use std::collections::HashSet;
    let phases = [
        AppLifecyclePhase::Active,
        AppLifecyclePhase::Inactive,
        AppLifecyclePhase::Background,
        AppLifecyclePhase::Foreground,
    ];
    let set: HashSet<_> = phases.into_iter().collect();
    assert_eq!(set.len(), 4);
    assert!(set.contains(&AppLifecyclePhase::Active));
    assert!(set.contains(&AppLifecyclePhase::Inactive));
}

#[test]
fn executor_is_test_and_now_advances() {
    let app = TestAppContext::single();
    let executor = app.executor();
    assert!(executor.is_test());
    assert!(executor.is_main_thread());
    let before = executor.now();
    executor.advance_clock(Duration::from_millis(125));
    let after = executor.now();
    assert_eq!(after.duration_since(before), Duration::from_millis(125));
}

#[test]
fn executor_num_cpus_default_and_override() {
    let app = TestAppContext::single();
    let executor = app.executor();
    assert_eq!(executor.num_cpus(), 4);
    executor.set_num_cpus(7);
    assert_eq!(executor.num_cpus(), 7);
    executor.set_num_cpus(1);
    assert_eq!(executor.num_cpus(), 1);
    executor.set_num_cpus(0);
    assert_eq!(executor.num_cpus(), 4);
}

#[gpui::test]
fn foreground_spawn_runs_on_run_until_parked(cx: &mut TestAppContext) {
    let ran = std::rc::Rc::new(Cell::new(false));
    let task = cx.foreground_executor().spawn({
        let ran = ran.clone();
        async move {
            ran.set(true);
        }
    });
    assert!(!ran.get());
    cx.run_until_parked();
    assert!(ran.get());
    drop(task);
}

#[gpui::test]
fn foreground_spawn_with_priority_runs(cx: &mut TestAppContext) {
    let ran = std::rc::Rc::new(Cell::new(false));
    let task = cx
        .foreground_executor()
        .spawn_with_priority(crate::Priority::default(), {
            let ran = ran.clone();
            async move {
                ran.set(true);
            }
        });
    cx.run_until_parked();
    assert!(ran.get());
    drop(task);
}

#[gpui::test]
fn background_spawn_runs_on_run_until_parked(cx: &mut TestAppContext) {
    let count = Arc::new(AtomicUsize::new(0));
    let task = cx.executor().spawn({
        let count = count.clone();
        async move {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    cx.run_until_parked();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    drop(task);
}

#[gpui::test]
fn background_spawn_with_priority_runs(cx: &mut TestAppContext) {
    let value = Arc::new(AtomicUsize::new(0));
    let task = cx
        .executor()
        .spawn_with_priority(crate::Priority::default(), {
            let value = value.clone();
            async move {
                value.store(9, Ordering::SeqCst);
            }
        });
    cx.run_until_parked();
    assert_eq!(value.load(Ordering::SeqCst), 9);
    drop(task);
}

#[gpui::test]
fn zero_duration_timer_completes_immediately(cx: &mut TestAppContext) {
    let completed = std::rc::Rc::new(Cell::new(false));
    let task = cx.foreground_executor().spawn({
        let completed = completed.clone();
        let executor = cx.executor();
        async move {
            executor.timer(Duration::ZERO).await;
            completed.set(true);
        }
    });
    cx.run_until_parked();
    assert!(completed.get());
    drop(task);
}

#[gpui::test]
fn timer_waits_until_clock_advances(cx: &mut TestAppContext) {
    let completed = std::rc::Rc::new(Cell::new(false));
    let executor = cx.executor();
    let task = cx.foreground_executor().spawn({
        let completed = completed.clone();
        async move {
            executor.timer(Duration::from_millis(100)).await;
            completed.set(true);
        }
    });
    cx.run_until_parked();
    assert!(!completed.get());
    cx.executor().advance_clock(Duration::from_millis(99));
    cx.run_until_parked();
    assert!(!completed.get());
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(completed.get());
    drop(task);
}

#[gpui::test]
fn timers_fire_in_deadline_order(cx: &mut TestAppContext) {
    let order = std::rc::Rc::new(RefCell::new(Vec::new()));
    let executor = cx.executor();
    let late = cx.foreground_executor().spawn({
        let order = order.clone();
        let executor = executor.clone();
        async move {
            executor.timer(Duration::from_millis(100)).await;
            order.borrow_mut().push("late");
        }
    });
    let early = cx.foreground_executor().spawn({
        let order = order.clone();
        let executor = executor;
        async move {
            executor.timer(Duration::from_millis(50)).await;
            order.borrow_mut().push("early");
        }
    });
    cx.run_until_parked();
    assert!(order.borrow().is_empty());
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    assert_eq!(*order.borrow(), vec!["early"]);
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    assert_eq!(*order.borrow(), vec!["early", "late"]);
    drop(late);
    drop(early);
}

#[gpui::test]
fn timer_and_clock_share_the_same_time_origin(cx: &mut TestAppContext) {
    let executor = cx.executor();
    let start = executor.now();
    executor.advance_clock(Duration::from_millis(40));
    assert_eq!(
        executor.now().duration_since(start),
        Duration::from_millis(40)
    );
}

#[gpui::test]
async fn scoped_background_tasks_complete(cx: &mut TestAppContext) {
    let count = Arc::new(AtomicUsize::new(0));
    let executor = cx.executor();
    executor
        .scoped(|scope| {
            for _ in 0..4 {
                let count = count.clone();
                scope.spawn(async move {
                    count.fetch_add(1, Ordering::SeqCst);
                });
            }
        })
        .await;
    assert_eq!(count.load(Ordering::SeqCst), 4);
}

#[gpui::test]
fn timer_future_completes_after_clock_advance_with_block_test(cx: &mut TestAppContext) {
    let fired = std::rc::Rc::new(Cell::new(false));
    let executor = cx.executor();
    let start = executor.now();
    let task = cx.foreground_executor().spawn({
        let fired = fired.clone();
        async move {
            executor.timer(Duration::from_millis(10)).await;
            fired.set(true);
        }
    });
    cx.run_until_parked();
    assert!(!fired.get());
    cx.executor().advance_clock(Duration::from_millis(10));
    cx.run_until_parked();
    assert!(fired.get());
    assert!(cx.executor().now().duration_since(start) >= Duration::from_millis(10));
    drop(task);
}

#[gpui::test]
fn num_cpus_override_is_scoped_per_test_app(cx: &mut TestAppContext) {
    let executor = cx.executor();
    assert_eq!(executor.num_cpus(), 4);
    executor.set_num_cpus(3);
    assert_eq!(executor.num_cpus(), 3);
}

#[gpui::test]
fn executor_is_cloneable_and_shares_clock(cx: &mut TestAppContext) {
    let a = cx.executor();
    let b = a.clone();
    let before = a.now();
    b.advance_clock(Duration::from_millis(30));
    assert_eq!(a.now().duration_since(before), Duration::from_millis(30));
}

#[gpui::test]
fn foreground_task_cancellation_does_not_run_body(cx: &mut TestAppContext) {
    let ran = std::rc::Rc::new(Cell::new(false));
    {
        let task = cx.foreground_executor().spawn({
            let ran = ran.clone();
            async move {
                ran.set(true);
            }
        });
        drop(task);
    }
    cx.run_until_parked();
    assert!(!ran.get());
}

#[gpui::test]
fn background_task_cancellation_does_not_run_body(cx: &mut TestAppContext) {
    let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let task = cx.executor().spawn({
            let ran = ran.clone();
            async move {
                ran.store(true, Ordering::SeqCst);
            }
        });
        drop(task);
    }
    cx.run_until_parked();
    assert!(!ran.load(Ordering::SeqCst));
}

#[gpui::test]
fn timer_does_not_fire_early_on_large_clock_advance(cx: &mut TestAppContext) {
    let fired = std::rc::Rc::new(Cell::new(false));
    let executor = cx.executor();
    let task = cx.foreground_executor().spawn({
        let fired = fired.clone();
        async move {
            executor.timer(Duration::from_millis(500)).await;
            fired.set(true);
        }
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert!(!fired.get());
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert!(fired.get());
    drop(task);
}

#[gpui::test]
fn two_timers_same_deadline_both_complete(cx: &mut TestAppContext) {
    let fired = std::rc::Rc::new(Cell::new(0usize));
    let executor = cx.executor();
    let a = cx.foreground_executor().spawn({
        let fired = fired.clone();
        let executor = executor.clone();
        async move {
            executor.timer(Duration::from_millis(25)).await;
            fired.set(fired.get() + 1);
        }
    });
    let b = cx.foreground_executor().spawn({
        let fired = fired.clone();
        let executor = executor;
        async move {
            executor.timer(Duration::from_millis(25)).await;
            fired.set(fired.get() + 1);
        }
    });
    cx.run_until_parked();
    assert_eq!(fired.get(), 0);
    cx.executor().advance_clock(Duration::from_millis(25));
    cx.run_until_parked();
    assert_eq!(fired.get(), 2);
    drop(a);
    drop(b);
}

#[test]
fn test_app_context_new_app_shares_executor_mode() {
    let app = TestAppContext::single();
    let other = app.new_app();
    assert!(app.executor().is_test());
    assert!(other.executor().is_test());
    let before = app.executor().now();
    other.executor().advance_clock(Duration::from_millis(5));
    assert_eq!(
        app.executor().now().duration_since(before),
        Duration::from_millis(5)
    );
}
