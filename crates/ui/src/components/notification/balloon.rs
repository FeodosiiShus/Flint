use gpui::{ClickEvent, FontWeight};
use smallvec::SmallVec;

use crate::{
    BALLOON_CONTENT_INSETS, BALLOON_METRICS, ButtonLink, CloseButton, CloseButtonSize,
    SurfaceMotion, danger_color, exact_icon_size, link_color, prelude::*, strong_text,
    waiting_color,
};

const BALLOON_LINE_HEIGHT: Pixels = px(20.);
const BALLOON_GAP: Pixels = px(4.);
const BALLOON_ACTION_ROW_PADDING_TOP: Pixels = px(4.);
const MAX_MESSAGE_SHARE_OF_WINDOW: f32 = 0.6;

fn max_message_height(window: &Window, has_title: bool, has_actions: bool) -> Pixels {
    let chrome = BALLOON_CONTENT_INSETS.top
        + BALLOON_CONTENT_INSETS.bottom
        + BALLOON_METRICS.border_stroke_width * 2.
        + BALLOON_METRICS.window_inset * 2.;
    let title = if has_title {
        BALLOON_LINE_HEIGHT + BALLOON_GAP
    } else {
        px(0.)
    };
    let actions = if has_actions {
        BALLOON_GAP + BALLOON_ACTION_ROW_PADDING_TOP + BALLOON_LINE_HEIGHT
    } else {
        px(0.)
    };
    let window_height = window.viewport_size().height;
    (window_height - chrome - title - actions)
        .min(window_height * MAX_MESSAGE_SHARE_OF_WINDOW)
        .max(px(0.))
}

/// IntelliJ's notification balloon, the one notification surface of the app: a severity icon,
/// a title that wraps, an optional message, action links and a close (×) that shows on hover.
#[derive(IntoElement, RegisterComponent)]
pub struct Balloon {
    id: ElementId,
    severity: Severity,
    icon: Option<Icon>,
    title: Option<SharedString>,
    message: Option<BalloonMessage>,
    actions: SmallVec<[AnyElement; 2]>,
    more_actions: Option<AnyElement>,
    header_buttons: SmallVec<[AnyElement; 1]>,
    on_close: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    on_hover: Option<Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>>,
}

enum BalloonMessage {
    Text(SharedString),
    Element(AnyElement),
}

fn severity_glyph(severity: Severity, cx: &App) -> (IconName, Color) {
    match severity {
        Severity::Info => (IconName::Info, Color::Custom(link_color(cx))),
        Severity::Success => (IconName::Check, Color::Success),
        Severity::Warning => (IconName::Warning, waiting_color(cx)),
        Severity::Error => (IconName::XCircle, Color::Custom(danger_color(cx))),
    }
}

pub fn severity_icon(severity: Severity, cx: &App) -> Icon {
    let (name, color) = severity_glyph(severity, cx);
    Icon::new(name).size(IconSize::Medium).color(color)
}

impl Balloon {
    pub fn new(id: impl Into<ElementId>, severity: Severity) -> Self {
        Self {
            id: id.into(),
            severity,
            icon: None,
            title: None,
            message: None,
            actions: SmallVec::new(),
            more_actions: None,
            header_buttons: SmallVec::new(),
            on_close: None,
            on_hover: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon.size(IconSize::Medium));
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn message(mut self, message: impl Into<SharedString>) -> Self {
        let message: SharedString = message.into();
        if !message.is_empty() {
            self.message = Some(BalloonMessage::Text(message));
        }
        self
    }

    /// A message that needs more than a label, such as Markdown.
    pub fn message_element(mut self, message: impl IntoElement) -> Self {
        self.message = Some(BalloonMessage::Element(message.into_any_element()));
        self
    }

    /// Adds an action link. IntelliJ shows two; put the rest in [`Self::more_actions`].
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let index = self.actions.len();
        let label: SharedString = label.into();
        self.actions.push(
            div()
                .debug_selector(move || format!("BALLOON_ACTION_{index}"))
                .min_w_0()
                .max_w_full()
                .child(ButtonLink::action(
                    ("balloon-action", index),
                    label,
                    move |event, window, cx| on_click(event, window, cx),
                ))
                .into_any_element(),
        );
        self
    }

    pub fn more_actions(mut self, trigger: impl IntoElement) -> Self {
        self.more_actions = Some(
            div()
                .debug_selector(|| "BALLOON_MORE_ACTIONS".into())
                .child(trigger)
                .into_any_element(),
        );
        self
    }

    /// A button shown next to the close button, such as Copy.
    pub fn header_button(mut self, button: impl IntoElement) -> Self {
        self.header_buttons.push(button.into_any_element());
        self
    }

    pub fn on_close(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Box::new(handler));
        self
    }

    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Balloon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            severity,
            icon,
            title,
            message,
            actions,
            more_actions,
            header_buttons,
            on_close,
            on_hover,
        } = self;
        let has_title = title.is_some();
        let has_actions = !actions.is_empty() || more_actions.is_some();
        let message_max_height = max_message_height(window, has_title, has_actions);

        let action_row = has_actions.then(|| {
            h_flex()
                .debug_selector(|| "BALLOON_ACTIONS".into())
                .flex_none()
                .flex_wrap()
                .items_center()
                .pt(BALLOON_ACTION_ROW_PADDING_TOP)
                .gap_x(BALLOON_METRICS.action_gap)
                .gap_y(px(4.))
                .children(actions)
                .children(more_actions)
        });

        let message = message.map(|message| {
            let content = match message {
                BalloonMessage::Text(message) => {
                    let label = Label::new(message);
                    if has_title {
                        label.color(Color::Muted).into_any_element()
                    } else {
                        label.into_any_element()
                    }
                }
                BalloonMessage::Element(element) => element,
            };
            div()
                .id("balloon-message")
                .debug_selector(|| "BALLOON_MESSAGE".into())
                .max_h(message_max_height)
                .overflow_y_scroll()
                .child(content)
        });

        let has_header_buttons = !header_buttons.is_empty() || on_close.is_some();
        let close_column = has_header_buttons.then(|| {
            h_flex()
                .h(px(20.))
                .flex_none()
                .items_center()
                .gap(px(4.))
                .children(header_buttons)
                .when_some(on_close, |this, on_close| {
                    this.child(
                        CloseButton::new("balloon-close", CloseButtonSize::Header)
                            .on_click(move |event, window, cx| on_close(event, window, cx)),
                    )
                })
        });

        let balloon = h_flex()
            .id(id)
            .block_mouse_except_scroll()
            .w(BALLOON_METRICS.width)
            .line_height(px(20.))
            .items_start()
            .gap_x(BALLOON_CONTENT_INSETS.gap)
            .pt(BALLOON_CONTENT_INSETS.top)
            .pb(BALLOON_CONTENT_INSETS.bottom)
            .pl(BALLOON_CONTENT_INSETS.left)
            .pr(BALLOON_CONTENT_INSETS.right)
            .balloon_surface(cx)
            .when_some(on_hover, |this, on_hover| {
                this.on_hover(move |hovered, window, cx| on_hover(hovered, window, cx))
            })
            .child(
                h_flex()
                    .flex_none()
                    .w(BALLOON_METRICS.icon_column_width)
                    .pt((BALLOON_LINE_HEIGHT - px(16.)) / 2.)
                    .pl(BALLOON_METRICS.icon_offset_x)
                    .child(
                        icon.unwrap_or_else(|| severity_icon(severity, cx))
                            .size(exact_icon_size(px(16.), window.rem_size())),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(BALLOON_GAP)
                    .when_some(title, |this, title| {
                        this.child(
                            div().debug_selector(|| "BALLOON_TITLE".into()).child(
                                Label::new(title)
                                    .color(Color::Custom(strong_text(cx)))
                                    .weight(FontWeight::SEMIBOLD),
                            ),
                        )
                    })
                    .children(message)
                    .when_some(action_row, |this, action_row| this.child(action_row)),
            )
            .when_some(close_column, |this, close_column| this.child(close_column));
        // Each notification draws its balloon in a view of its own, so the motion runs once per
        // notification.
        SurfaceMotion::BALLOON.present("balloon-motion", balloon, cx)
    }
}

impl Component for Balloon {
    fn scope() -> ComponentScope {
        ComponentScope::Notification
    }

    fn name() -> &'static str {
        "Balloon"
    }

    fn description() -> &'static str {
        "A notification in the corner of the window."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let balloon = |name: &'static str, severity| {
            Balloon::new(example_id("balloon", name), severity).on_close(|_, _, _| {})
        };
        let full = |name| {
            balloon(name, Severity::Success)
                .title("Pushed 2 commits")
                .message("feature/css-modules is now on origin.")
                .action("Create pull request", |_, _, _| {})
                .action("Show log", |_, _, _| {})
        };
        v_flex()
            .child(
                example_group_with_title(
                    "Parts",
                    vec![
                        single_example(
                            "Title",
                            balloon("title", Severity::Info)
                                .title("The index is up to date")
                                .into_any_element(),
                        ),
                        single_example(
                            "Title and text",
                            balloon("text", Severity::Info)
                                .title("Indexing is done")
                                .message("3,310 files can be searched now.")
                                .into_any_element(),
                        ),
                        single_example(
                            "Title and an action",
                            balloon("action", Severity::Info)
                                .title("An update is ready")
                                .action("Restart", |_, _, _| {})
                                .into_any_element(),
                        ),
                        single_example("All of them", full("all").into_any_element()),
                        single_example(
                            "Long text wraps",
                            balloon("long", Severity::Info)
                                .title("The branch feature/css-modules-for-every-button was renamed")
                                .message("Its 12 commits stay as they are, and the branch on origin keeps its old name.")
                                .into_any_element(),
                        ),
                    ],
                )
                .description("360 px wide, at most two actions."),
            )
            .child(example_group_with_title(
                "Kinds",
                vec![
                    single_example(
                        "Went well",
                        balloon("success", Severity::Success)
                            .title("Fetched")
                            .into_any_element(),
                    ),
                    single_example(
                        "Warning",
                        balloon("warning", Severity::Warning)
                            .title("2 files were skipped")
                            .into_any_element(),
                    ),
                    single_example(
                        "Error",
                        balloon("error", Severity::Error)
                            .title("The push failed")
                            .message("The branch on origin has newer commits.")
                            .action("Pull", |_, _, _| {})
                            .into_any_element(),
                    ),
                ],
            ))
            .child(example_group_with_title(
                "States",
                vec![
                    single_example("Mouse over it", full("hovered").into_any_element())
                        .state(ExampleState::Hovered),
                ],
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SurfaceKind;
    use gpui::{Context, FocusHandle, Render, TestAppContext, VisualTestContext, size};
    use settings::SettingsStore;
    use std::{cell::Cell, rc::Rc};

    struct BalloonTest {
        message: SharedString,
        focus_handle: FocusHandle,
        clicked: Rc<Cell<usize>>,
    }

    impl Render for BalloonTest {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            window.set_rem_size(px(15.));
            let clicked = self.clicked.clone();
            div()
                .size_full()
                .p(px(8.))
                .track_focus(&self.focus_handle)
                .child(
                    Balloon::new("balloon-test", Severity::Info)
                        .title("A title")
                        .message(self.message.clone())
                        .action("Retry", move |_, _, _| clicked.set(clicked.get() + 1))
                        .on_close(|_, _, _| {}),
                )
        }
    }

    fn init_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    fn draw_balloon(message: String, cx: &mut TestAppContext) -> &mut VisualTestContext {
        init_theme(cx);
        let (_, cx) = cx.add_window_view(move |_, cx| BalloonTest {
            message: message.into(),
            focus_handle: cx.focus_handle(),
            clicked: Rc::new(Cell::new(0)),
        });
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn the_keyboard_reaches_and_clicks_the_action_of_a_balloon(cx: &mut TestAppContext) {
        init_theme(cx);
        let clicked = Rc::new(Cell::new(0));
        let clicked_for_view = clicked.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| BalloonTest {
            message: "A message".into(),
            focus_handle: cx.focus_handle(),
            clicked: clicked_for_view,
        });
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let focus_handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.update(|window, cx| {
            window.focus(&focus_handle, cx);
            window.focus_next(cx);
        });
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").expect("the key is known"),
        });
        assert_eq!(clicked.get(), 1);
    }

    #[gpui::test]
    fn severity_icons_follow_the_intellij_balloon_colors(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            let (name, color) = severity_glyph(Severity::Info, cx);
            assert!(matches!(name, IconName::Info));
            assert_eq!(color, Color::Custom(link_color(cx)));
            let (name, color) = severity_glyph(Severity::Warning, cx);
            assert!(matches!(name, IconName::Warning));
            assert_eq!(color, waiting_color(cx));
            let (name, color) = severity_glyph(Severity::Error, cx);
            assert!(matches!(name, IconName::XCircle));
            assert_eq!(color, Color::Custom(danger_color(cx)));
            let (name, _) = severity_glyph(Severity::Success, cx);
            assert!(matches!(name, IconName::Check));
        });
    }

    #[gpui::test]
    fn a_balloon_with_a_title_a_message_and_actions_is_96_px_high(cx: &mut TestAppContext) {
        let cx = draw_balloon("Flint starts with the next launch.".to_string(), cx);
        let balloon = cx
            .debug_bounds(SurfaceKind::Balloon.debug_selector())
            .expect("the balloon is painted");
        assert_eq!(balloon.size.height, px(96.));
    }

    #[gpui::test]
    fn a_very_long_message_scrolls_and_keeps_actions_and_close_in_the_window(
        cx: &mut TestAppContext,
    ) {
        let message = "The notification text keeps going. ".repeat(80);
        let cx = draw_balloon(message, cx);
        let balloon = cx
            .debug_bounds(SurfaceKind::Balloon.debug_selector())
            .expect("the balloon is painted");
        let actions = cx
            .debug_bounds("BALLOON_ACTIONS")
            .expect("the actions are painted");
        let close = cx
            .debug_bounds("CLOSE_BUTTON-balloon-close")
            .expect("the close button is painted");
        let message = cx
            .debug_bounds("BALLOON_MESSAGE")
            .expect("the message is painted");
        assert!(message.size.height <= px(180.), "{message:?}");
        assert!(balloon.bottom() <= px(292.), "{balloon:?}");
        assert!(
            balloon.contains(&actions.center()),
            "{actions:?} in {balloon:?}"
        );
        assert!(
            balloon.contains(&close.center()),
            "{close:?} in {balloon:?}"
        );
    }
}
