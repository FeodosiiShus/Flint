use gpui::{ClickEvent, FontWeight};
use smallvec::SmallVec;

use crate::{
    BALLOON_CONTENT_INSETS, BALLOON_METRICS, CloseButton, CloseButtonSize, SurfaceMotion,
    exact_icon_size, prelude::*, strong_text,
};

const MAX_MESSAGE_HEIGHT_FRACTION: f32 = 0.6;

/// IntelliJ's notification balloon, the one notification surface of the app: a severity icon,
/// a title that wraps, an optional message, action links and a close (×) that shows on hover.
#[derive(IntoElement, RegisterComponent)]
pub struct Balloon {
    id: ElementId,
    icon: Icon,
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

fn severity_glyph(severity: Severity) -> (IconName, Color) {
    match severity {
        Severity::Info => (IconName::Info, Color::Accent),
        Severity::Success => (IconName::Check, Color::Success),
        Severity::Warning => (IconName::Warning, Color::Warning),
        Severity::Error => (IconName::XCircle, Color::Error),
    }
}

pub fn severity_icon(severity: Severity) -> Icon {
    let (name, color) = severity_glyph(severity);
    Icon::new(name).size(IconSize::Medium).color(color)
}

impl Balloon {
    pub fn new(id: impl Into<ElementId>, severity: Severity) -> Self {
        Self {
            id: id.into(),
            icon: severity_icon(severity),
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
        self.icon = icon.size(IconSize::Medium);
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
            BalloonLink::new(("balloon-action", index), label)
                .debug_selector(format!("BALLOON_ACTION_{index}"))
                .on_click(on_click)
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

        let action_row = has_actions.then(|| {
            h_flex()
                .debug_selector(|| "BALLOON_ACTIONS".into())
                .flex_none()
                .flex_wrap()
                .items_center()
                .pt(px(4.))
                .gap_x(BALLOON_METRICS.action_gap)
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
                .max_h(vh(MAX_MESSAGE_HEIGHT_FRACTION, window))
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
            .occlude()
            .w(BALLOON_METRICS.width)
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
                    .pt(px(2.))
                    .pl(BALLOON_METRICS.icon_offset_x)
                    .child(icon.size(exact_icon_size(px(16.), window.rem_size()))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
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

/// An accent text link, as IntelliJ draws notification actions.
#[derive(IntoElement)]
pub struct BalloonLink {
    id: ElementId,
    label: SharedString,
    debug_selector: Option<String>,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl BalloonLink {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            debug_selector: None,
            on_click: None,
        }
    }

    fn debug_selector(mut self, selector: String) -> Self {
        self.debug_selector = Some(selector);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for BalloonLink {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .when_some(self.debug_selector, |this, selector| {
                this.debug_selector(move || selector)
            })
            .flex_none()
            .cursor_pointer()
            .text_ui(cx)
            .text_color(cx.theme().colors().text_accent)
            .hover(|style| style.underline())
            .child(self.label)
            .when_some(self.on_click, |this, on_click| {
                this.on_click(move |event, window, cx| on_click(event, window, cx))
            })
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

    #[test]
    fn severity_icons_follow_the_intellij_balloon_colors() {
        assert!(matches!(
            severity_glyph(Severity::Info),
            (IconName::Info, Color::Accent)
        ));
        assert!(matches!(
            severity_glyph(Severity::Warning),
            (IconName::Warning, Color::Warning)
        ));
        assert!(matches!(
            severity_glyph(Severity::Error),
            (IconName::XCircle, Color::Error)
        ));
    }
}
