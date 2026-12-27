use super::Button;
use crate::prelude::*;
use crate::{HOVER_FILL_OPACITY, KeybindingPosition, LabelSize, OPEN_FILL_OPACITY, light_fill};
use gpui::{
    Context, ElementId, Hsla, Modifiers, Render, SharedString, TestAppContext, VisualTestContext,
};

fn button() -> Button {
    Button::new("save", "Save")
}

#[test]
fn button_new_initializes_defaults() {
    let button = button();
    assert_eq!(button.label, SharedString::new_static("Save"));
    assert_eq!(button.label_color, None);
    assert_eq!(button.label_size, None);
    assert_eq!(button.selected_label, None);
    assert_eq!(button.selected_label_color, None);
    assert!(button.start_icon.is_none());
    assert!(button.end_icon.is_none());
    assert!(button.key_binding.is_none());
    assert_eq!(button.key_binding_position, KeybindingPosition::End);
    assert_eq!(button.alpha, None);
    assert!(!button.truncate);
    assert!(!button.loading);
    assert!(!button.spread_content);
    assert_eq!(button.base.id(), &ElementId::from("save"));
    assert_eq!(button.base.style, ButtonStyle::Subtle);
    assert!(button.base.size == ButtonSize::Default);
    assert!(!button.base.disabled);
    assert!(!button.base.selected);
    assert_eq!(button.base.selected_style, None);
    assert_eq!(button.base.aria_label, None);
    assert_eq!(button.base.aria_value, None);
}

#[test]
fn button_color_sets_and_clears_label_color() {
    let button = button().color(Color::Error);
    assert_eq!(button.label_color, Some(Color::Error));
    let button = button.color(None);
    assert_eq!(button.label_color, None);
}

#[test]
fn button_label_size_sets_and_clears_size() {
    let button = button().label_size(LabelSize::Large);
    assert_eq!(button.label_size, Some(LabelSize::Large));
    let button = button.label_size(None::<LabelSize>);
    assert_eq!(button.label_size, None);
}

#[test]
fn button_selected_label_sets_and_clears_text() {
    let button = button().selected_label("Saved");
    assert_eq!(
        button.selected_label,
        Some(SharedString::new_static("Saved"))
    );
    let button = button.selected_label("Selected");
    assert_eq!(
        button.selected_label,
        Some(SharedString::new_static("Selected"))
    );
    let button = button.selected_label::<SharedString>(None);
    assert_eq!(button.selected_label, None);
}

#[test]
fn button_selected_label_color_sets_and_clears_color() {
    let button = button().selected_label_color(Color::Success);
    assert_eq!(button.selected_label_color, Some(Color::Success));
    let button = button.selected_label_color(None);
    assert_eq!(button.selected_label_color, None);
}

#[test]
fn button_start_icon_sets_and_clears_icon() {
    let button = button().start_icon(Icon::new(IconName::Check));
    assert!(button.start_icon.is_some());
    let button = button.start_icon(None);
    assert!(button.start_icon.is_none());
}

#[test]
fn button_end_icon_sets_and_clears_icon() {
    let button = button().end_icon(Icon::new(IconName::ChevronDown));
    assert!(button.end_icon.is_some());
    let button = button.end_icon(None);
    assert!(button.end_icon.is_none());
}

#[test]
fn button_key_binding_position_can_be_set_to_start() {
    let button = button().key_binding_position(KeybindingPosition::Start);
    assert_eq!(button.key_binding_position, KeybindingPosition::Start);
    let button = button.key_binding_position(KeybindingPosition::End);
    assert_eq!(button.key_binding_position, KeybindingPosition::End);
}

#[test]
fn button_alpha_sets_value() {
    let button = button().alpha(0.5);
    assert_eq!(button.alpha, Some(0.5));
    let button = button.alpha(1.0);
    assert_eq!(button.alpha, Some(1.0));
}

#[test]
fn button_truncate_sets_flag() {
    assert!(button().truncate(true).truncate);
    assert!(!button().truncate(true).truncate(false).truncate);
}

#[test]
fn button_loading_sets_flag() {
    assert!(button().loading(true).loading);
    assert!(!button().loading(true).loading(false).loading);
}

#[test]
fn button_spread_content_sets_flag() {
    assert!(button().spread_content(true).spread_content);
    assert!(!button().spread_content(false).spread_content);
}

#[test]
fn button_aria_label_and_value_update_base() {
    let button = button().aria_label("Save file").aria_value("unsaved");
    assert_eq!(
        button.base.aria_label,
        Some(SharedString::new_static("Save file"))
    );
    assert_eq!(
        button.base.aria_value,
        Some(SharedString::new_static("unsaved"))
    );
}

#[test]
fn button_chrome_region_updates_base() {
    let button = button().chrome_region(crate::ChromeRegion::TitleBar);
    assert_eq!(
        button.base.chrome_region,
        Some(crate::ChromeRegion::TitleBar)
    );
}

#[test]
fn button_style_and_size_update_base() {
    let button = button().style(ButtonStyle::Filled).size(ButtonSize::Medium);
    assert_eq!(button.base.style, ButtonStyle::Filled);
    assert!(button.base.size == ButtonSize::Medium);
}

#[test]
fn button_toggle_state_updates_base_selected() {
    let button = button().toggle_state(true);
    assert!(button.base.selected);
    let button = button.toggle_state(false);
    assert!(!button.base.selected);
}

#[test]
fn button_selected_style_updates_base() {
    let button = button().selected_style(ButtonStyle::Tinted(crate::TintColor::Accent));
    assert_eq!(
        button.base.selected_style,
        Some(ButtonStyle::Tinted(crate::TintColor::Accent))
    );
}

#[test]
fn button_disabled_updates_base() {
    let button = button().disabled(true);
    assert!(button.base.disabled);
    let button = button.disabled(false);
    assert!(!button.base.disabled);
}

struct GhostButtons;

impl Render for GhostButtons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .items_start()
            .child(
                div()
                    .uncovered_surface(cx)
                    .debug_selector(|| "ghost-on-glass".to_string())
                    .child(Button::new("glass", "Glass")),
            )
            .child(
                div()
                    .debug_selector(|| "ghost-on-theme".to_string())
                    .child(Button::new("theme", "Theme")),
            )
    }
}

fn hover_fill(cx: &mut VisualTestContext, selector: &'static str) -> Option<Hsla> {
    let center = cx
        .debug_bounds(selector)
        .expect("the button is painted")
        .center();
    cx.simulate_mouse_move(center, None, Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        let position = center.scale(window.scale_factor());
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.bounds.contains(&position))
            .filter_map(|quad| Some((quad.order, quad.background.as_solid()?)))
            .filter(|(_, color)| color.a > 0.)
            .max_by_key(|(order, _)| *order)
            .map(|(_, color)| color)
    })
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = settings::SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

#[gpui::test]
fn a_button_has_the_same_light_fill_under_the_mouse_on_glass_and_off_it(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| GhostButtons);
    let fill = cx.update(|_, cx| light_fill(HOVER_FILL_OPACITY, cx));
    assert_eq!(hover_fill(cx, "ghost-on-glass"), Some(fill));
    assert_eq!(hover_fill(cx, "ghost-on-theme"), Some(fill));
}

struct EveryStyle;

const STYLES: [ButtonStyle; 4] = [
    ButtonStyle::Primary,
    ButtonStyle::Secondary,
    ButtonStyle::Danger,
    ButtonStyle::Ghost,
];

impl Render for EveryStyle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().children(STYLES.map(|style| {
            div()
                .debug_selector(move || format!("BUTTON-{style:?}"))
                .child(
                    Button::new(SharedString::from(format!("{style:?}")), "Save")
                        .style(style)
                        .size(ButtonSize::Medium)
                        .tab_index(0isize)
                        .on_click(|_, _, _| {}),
                )
        }))
    }
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn no_state_of_a_button_changes_its_size_or_moves_its_neighbours(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| EveryStyle);
    let at_rest = cx.debug_bounds_with_prefix("BUTTON-");
    assert_eq!(at_rest.len(), STYLES.len());
    for (name, bounds) in &at_rest {
        cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
        draw(cx);
        assert_eq!(
            cx.debug_bounds_with_prefix("BUTTON-"),
            at_rest,
            "{name}, mouse"
        );
        cx.simulate_mouse_down(bounds.center(), gpui::MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(
            cx.debug_bounds_with_prefix("BUTTON-"),
            at_rest,
            "{name}, pressed"
        );
        cx.simulate_mouse_up(bounds.center(), gpui::MouseButton::Left, Modifiers::none());
        cx.simulate_keystrokes("f12");
        cx.update(|window, cx| window.focus_next(cx));
        draw(cx);
        assert_eq!(
            cx.debug_bounds_with_prefix("BUTTON-"),
            at_rest,
            "{name}, focus"
        );
    }
}

#[gpui::test]
fn the_focus_ring_shows_for_the_keyboard_and_not_for_a_click(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| EveryStyle);
    let rings = |cx: &mut VisualTestContext| {
        draw(cx);
        cx.update(|window, _| window.painted_shadows().len())
    };
    assert_eq!(rings(cx), 0, "at rest");
    let first = cx
        .debug_bounds("BUTTON-Primary")
        .expect("the button is painted");
    cx.simulate_click(first.center(), Modifiers::none());
    assert_eq!(rings(cx), 0, "after a click");
    cx.simulate_keystrokes("f12");
    for style in STYLES {
        cx.update(|window, cx| window.focus_next(cx));
        assert_eq!(rings(cx), 1, "{style:?} with the keyboard");
    }
}

struct FilledButtons;

impl Render for FilledButtons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .glass_fills([light_fill(OPEN_FILL_OPACITY, cx)])
            .debug_selector(|| "filled-on-glass".to_string())
            .child(
                Button::new("filled", "Filled")
                    .style(ButtonStyle::Filled)
                    .on_click(|_, _, _| {}),
            )
            .child(
                Button::new("chosen", "Chosen")
                    .toggle_state(true)
                    .selected_style(ButtonStyle::Filled)
                    .on_click(|_, _, _| {}),
            )
    }
}

#[gpui::test]
fn filled_button_keeps_its_fill_on_glass_of_the_same_colour(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| FilledButtons);
    let fill = cx.update(|_, cx| light_fill(OPEN_FILL_OPACITY, cx));
    let bounds = cx
        .debug_bounds("filled-on-glass")
        .expect("the button is painted");
    let away = bounds.bottom_left() + gpui::point(px(0.), px(40.));
    cx.simulate_mouse_move(away, None, Modifiers::none());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let filled = cx.update(|window, _| {
        let surface = bounds.scale(window.scale_factor());
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| surface.contains(&quad.bounds.center()))
            .filter(|quad| quad.background.as_solid() == Some(fill))
            .count()
    });
    assert_eq!(filled, 2, "both buttons are still told from the glass");
}

struct LoadingButtons;

impl Render for LoadingButtons {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let placed = |id: &'static str, icon: Option<IconName>, loading: bool| {
            let button = Button::new(id, "Pull changes")
                .size(crate::ButtonSize::Medium)
                .when_some(icon, |button, icon| button.start_icon(Icon::new(icon)))
                .loading(loading);
            div()
                .debug_selector(move || id.into())
                .flex_none()
                .child(button)
        };
        v_flex()
            .items_start()
            .child(placed("icon-at-rest", Some(IconName::ArrowDown), false))
            .child(placed("icon-loading", Some(IconName::ArrowDown), true))
            .child(placed("text-at-rest", None, false))
            .child(placed("text-loading", None, true))
    }
}

#[gpui::test]
fn a_button_that_waits_keeps_its_width(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| LoadingButtons);
    let mut width = |selector| cx.debug_bounds(selector).expect("it is drawn").size.width;
    assert_eq!(width("icon-loading"), width("icon-at-rest"));
    assert_eq!(width("text-loading"), width("text-at-rest"));
}

#[gpui::test]
fn a_button_without_an_icon_shows_the_spinner_in_the_middle(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| LoadingButtons);
    let button = cx.debug_bounds("text-loading").expect("it is drawn");
    let spinner = cx
        .debug_bounds_with_prefix("SPINNER")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .find(|spinner| button.contains(&spinner.center()))
        .expect("the button shows a spinner");
    let off_center = spinner.center().x - button.center().x;
    assert!(off_center.abs() <= px(1.), "it is {off_center:?} off");
}

#[gpui::test]
fn a_button_that_waits_keeps_its_name(cx: &mut TestAppContext) {
    init(cx);
    let cx = cx.add_empty_window();
    // As the worktree picker shows it while a worktree is deleted: only the ring can be seen.
    let name = cx.update(|window, cx| {
        Button::new("delete-worktree", "Deleting…")
            .loading(true)
            .disabled(true)
            .render(window, cx)
            .aria_label
    });
    assert_eq!(name, Some("Deleting…".into()));
}

#[test]
fn button_builder_preserves_label() {
    let button = Button::new("id", "Label")
        .color(Color::Accent)
        .alpha(0.75)
        .truncate(true)
        .loading(true);
    assert_eq!(button.label, SharedString::new_static("Label"));
    assert_eq!(button.label_color, Some(Color::Accent));
    assert_eq!(button.alpha, Some(0.75));
    assert!(button.truncate);
    assert!(button.loading);
}
