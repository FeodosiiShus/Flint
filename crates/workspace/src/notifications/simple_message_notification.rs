use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, DismissEvent, EventEmitter, FocusHandle, Focusable, ParentElement, Render,
    SharedString, Styled, Task,
};
use ui::{
    BALLOON_MAX_VISIBLE_ACTIONS, Balloon, CopyButton, Tooltip, danger_color, prelude::*,
    severity_icon, waiting_color,
};

use crate::SuppressNotification;
use crate::workspace_error::{ErrorAction, ErrorActionHandler, ErrorSeverity, WorkspaceError};

use super::{Notification, SuppressEvent};

const FADE_OUT_DURATION: Duration = Duration::from_secs(2);
const FADE_TO_FULL_OPACITY_DURATION: Duration = Duration::from_millis(200);

pub(super) struct AutoHideState {
    remaining_dismiss_duration: Duration,
    timer_started: Option<Instant>,
    hovered: bool,
    fade: Option<AutoHideFade>,
    task: Option<Task<()>>,
}

enum AutoHideFade {
    FadingOut {
        started_at: Instant,
    },
    FadingIn {
        started_at: Instant,
        start_opacity: f32,
    },
}

impl AutoHideState {
    fn new(duration: Duration, cx: &mut Context<MessageNotification>) -> Self {
        let mut this = Self {
            remaining_dismiss_duration: duration,
            timer_started: None,
            hovered: false,
            fade: None,
            task: None,
        };
        this.schedule(cx);
        this
    }

    fn schedule(&mut self, cx: &mut Context<MessageNotification>) {
        if self.task.is_some() || self.hovered {
            return;
        }

        let duration = self.remaining_dismiss_duration;
        self.timer_started = Some(Instant::now());
        self.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            if let Err(error) = this.update(cx, |this, cx| {
                if let Some(auto_hide) = this.auto_hide.as_mut() {
                    auto_hide.finish_timer();
                    if !auto_hide.hovered {
                        if cx.reduce_motion() {
                            cx.emit(DismissEvent);
                        } else {
                            auto_hide.start_fading_out();
                            cx.notify();
                        }
                    }
                }
            }) {
                log::error!("failed to update auto-hiding notification: {error:?}");
            }
        }));
    }

    fn set_hovered(&mut self, hovered: bool, cx: &mut Context<MessageNotification>) {
        if self.hovered == hovered {
            return;
        }

        self.hovered = hovered;
        if hovered {
            self.remaining_dismiss_duration = self.remaining_dismiss_duration();
            self.timer_started = None;
            self.task.take();

            if matches!(self.fade, Some(AutoHideFade::FadingOut { .. })) {
                let start_opacity = self.opacity();
                self.fade = Some(AutoHideFade::FadingIn {
                    started_at: Instant::now(),
                    start_opacity,
                });
            }
        } else {
            if matches!(self.fade, Some(AutoHideFade::FadingIn { .. })) {
                self.fade = None;
            }
            self.schedule(cx);
        }
        cx.notify();
    }

    fn refresh_animation(&mut self) -> bool {
        match self.fade {
            Some(AutoHideFade::FadingOut { started_at })
                if started_at.elapsed() >= FADE_OUT_DURATION =>
            {
                true
            }
            Some(AutoHideFade::FadingIn { started_at, .. })
                if started_at.elapsed() >= FADE_TO_FULL_OPACITY_DURATION =>
            {
                self.fade = None;
                false
            }
            _ => false,
        }
    }

    fn needs_animation_frame(&self) -> bool {
        self.fade.is_some()
    }

    fn opacity(&self) -> f32 {
        match self.fade {
            Some(AutoHideFade::FadingOut { started_at }) => {
                1.0 - duration_progress(started_at.elapsed(), FADE_OUT_DURATION)
            }
            Some(AutoHideFade::FadingIn {
                started_at,
                start_opacity,
            }) => {
                let progress =
                    duration_progress(started_at.elapsed(), FADE_TO_FULL_OPACITY_DURATION);
                start_opacity + (1.0 - start_opacity) * progress
            }
            None => 1.0,
        }
    }

    fn finish_timer(&mut self) {
        self.task.take();
        self.timer_started = None;
        self.remaining_dismiss_duration = Duration::ZERO;
    }

    fn start_fading_out(&mut self) {
        self.fade = Some(AutoHideFade::FadingOut {
            started_at: Instant::now(),
        });
    }

    fn remaining_dismiss_duration(&self) -> Duration {
        self.timer_started
            .map_or(self.remaining_dismiss_duration, |timer_started| {
                self.remaining_dismiss_duration
                    .saturating_sub(timer_started.elapsed())
            })
    }
}

fn duration_progress(elapsed: Duration, duration: Duration) -> f32 {
    if duration.is_zero() {
        1.0
    } else {
        (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.0)
    }
}

#[derive(Clone, Copy)]
enum NotificationAction {
    Primary,
    Secondary,
    MoreInfo,
}

#[derive(RegisterComponent)]
pub struct MessageNotification {
    focus_handle: FocusHandle,
    build_content: Option<Box<dyn Fn(&mut Window, &mut Context<Self>) -> AnyElement>>,
    plain_message: Option<SharedString>,
    content_icon: Option<IconName>,
    content_icon_color: Option<Color>,
    secondary_content: Option<SharedString>,
    copy_text: Option<SharedString>,
    primary_message: Option<SharedString>,
    primary_on_click: Option<Arc<dyn Fn(&mut Window, &mut Context<Self>)>>,
    secondary_message: Option<SharedString>,
    secondary_on_click: Option<Arc<dyn Fn(&mut Window, &mut Context<Self>)>>,
    more_info_message: Option<SharedString>,
    more_info_url: Option<Arc<str>>,
    show_close_button: bool,
    show_suppress_button: bool,
    title: Option<SharedString>,
    auto_hide: Option<AutoHideState>,
}

impl Focusable for MessageNotification {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for MessageNotification {}
impl EventEmitter<SuppressEvent> for MessageNotification {}

impl Notification for MessageNotification {}

impl FluentBuilder for MessageNotification {}

impl MessageNotification {
    pub fn new<S>(message: S, cx: &mut App) -> MessageNotification
    where
        S: Into<SharedString>,
    {
        let mut notification = Self::empty(cx);
        notification.plain_message = Some(message.into());
        notification
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn plain_message(&self) -> Option<&SharedString> {
        self.plain_message.as_ref()
    }

    pub fn new_from_builder<F>(cx: &mut App, content: F) -> MessageNotification
    where
        F: 'static + Fn(&mut Window, &mut Context<Self>) -> AnyElement,
    {
        let mut notification = Self::empty(cx);
        notification.build_content = Some(Box::new(content));
        notification
    }

    fn empty(cx: &mut App) -> MessageNotification {
        Self {
            build_content: None,
            plain_message: None,
            content_icon: None,
            content_icon_color: None,
            secondary_content: None,
            copy_text: None,
            primary_message: None,
            primary_on_click: None,
            secondary_message: None,
            secondary_on_click: None,
            more_info_message: None,
            more_info_url: None,
            show_close_button: true,
            show_suppress_button: true,
            title: None,
            focus_handle: cx.focus_handle(),
            auto_hide: None,
        }
    }

    pub fn primary_message<S>(mut self, message: S) -> Self
    where
        S: Into<SharedString>,
    {
        self.primary_message = Some(message.into());
        self
    }

    pub fn primary_on_click<F>(mut self, on_click: F) -> Self
    where
        F: 'static + Fn(&mut Window, &mut Context<Self>),
    {
        self.primary_on_click = Some(Arc::new(on_click));
        self
    }

    pub fn primary_on_click_arc<F>(mut self, on_click: Arc<F>) -> Self
    where
        F: 'static + Fn(&mut Window, &mut Context<Self>),
    {
        self.primary_on_click = Some(on_click);
        self
    }

    pub fn secondary_message<S>(mut self, message: S) -> Self
    where
        S: Into<SharedString>,
    {
        self.secondary_message = Some(message.into());
        self
    }

    pub fn secondary_on_click<F>(mut self, on_click: F) -> Self
    where
        F: 'static + Fn(&mut Window, &mut Context<Self>),
    {
        self.secondary_on_click = Some(Arc::new(on_click));
        self
    }

    pub fn secondary_on_click_arc<F>(mut self, on_click: Arc<F>) -> Self
    where
        F: 'static + Fn(&mut Window, &mut Context<Self>),
    {
        self.secondary_on_click = Some(on_click);
        self
    }

    pub fn more_info_message<S>(mut self, message: S) -> Self
    where
        S: Into<SharedString>,
    {
        self.more_info_message = Some(message.into());
        self
    }

    pub fn more_info_url<S>(mut self, url: S) -> Self
    where
        S: Into<Arc<str>>,
    {
        self.more_info_url = Some(url.into());
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn plain_message(&self) -> Option<&SharedString> {
        self.plain_message.as_ref()
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    pub fn show_close_button(mut self, show: bool) -> Self {
        self.show_close_button = show;
        self
    }

    /// Determines whether the given notification ID should be suppressible
    /// Suppressed notifications will not be shown anymor
    pub fn show_suppress_button(mut self, show: bool) -> Self {
        self.show_suppress_button = show;
        self
    }

    pub fn with_title<S>(mut self, title: S) -> Self
    where
        S: Into<SharedString>,
    {
        self.title = Some(title.into());
        self
    }

    pub fn content_icon(mut self, icon: IconName, color: Color) -> Self {
        self.content_icon = Some(icon);
        self.content_icon_color = Some(color);
        self
    }

    pub fn secondary_content<S: Into<SharedString>>(mut self, text: S) -> Self {
        self.secondary_content = Some(text.into());
        self
    }

    pub fn copy_text<S: Into<SharedString>>(mut self, text: S) -> Self {
        self.copy_text = Some(text.into());
        self
    }

    fn auto_dismiss(mut self, severity: ErrorSeverity, cx: &mut Context<Self>) -> Self {
        if let Some(delay) = severity.auto_dismiss_delay() {
            self.auto_hide = Some(AutoHideState::new(delay, cx));
        }
        self
    }

    pub fn from_workspace_error<E: WorkspaceError>(error: E, cx: &mut Context<Self>) -> Self {
        let primary_message = error.primary_message();
        let severity = error.severity();
        let primary_action = error.primary_action();
        let secondary_action = error.secondary_action();

        let (icon, color) = match severity {
            ErrorSeverity::Warning => (IconName::Warning, waiting_color(cx)),
            ErrorSeverity::Error | ErrorSeverity::Critical => {
                (IconName::XCircle, Color::Custom(danger_color(cx)))
            }
        };
        Self::new(primary_message.clone(), cx)
            .content_icon(icon, color)
            .copy_text(primary_message)
            .show_suppress_button(false)
            .when_some(error.secondary_message(), |this, text| {
                this.secondary_content(text)
            })
            .map(|this| {
                let ErrorAction {
                    label,
                    icon: _,
                    tooltip: _,
                    handler,
                } = primary_action;

                this.primary_message(label).map(|this| match handler {
                    ErrorActionHandler::Action(action) => {
                        this.primary_on_click(move |window, cx| {
                            window.dispatch_action(action.boxed_clone(), cx);
                        })
                    }
                    ErrorActionHandler::Dismiss => {
                        this.primary_on_click(move |_, cx| cx.emit(DismissEvent))
                    }
                })
            })
            .when_some(secondary_action, |this, action| {
                let ErrorAction {
                    label,
                    icon: _,
                    tooltip: _,
                    handler,
                } = action;

                this.secondary_message(label).map(|this| match handler {
                    ErrorActionHandler::Action(handler) => {
                        this.secondary_on_click(move |window, cx| {
                            window.dispatch_action(handler.boxed_clone(), cx);
                        })
                    }
                    ErrorActionHandler::Dismiss => {
                        this.secondary_on_click(move |_, cx| cx.emit(DismissEvent))
                    }
                })
            })
            .auto_dismiss(severity, cx)
    }

    fn on_hover_changed(&mut self, hovering: bool, cx: &mut Context<Self>) {
        if let Some(auto_hide) = self.auto_hide.as_mut() {
            auto_hide.set_hovered(hovering, cx);
        }
    }

    fn opacity(&self) -> f32 {
        self.auto_hide
            .as_ref()
            .map_or(1.0, |auto_hide| auto_hide.opacity())
    }

    fn needs_animation_frame(&self) -> bool {
        self.auto_hide
            .as_ref()
            .is_some_and(|auto_hide| auto_hide.needs_animation_frame())
    }

    fn action_label(&self, action: NotificationAction) -> Option<SharedString> {
        match action {
            NotificationAction::Primary => self.primary_message.clone(),
            NotificationAction::Secondary => self.secondary_message.clone(),
            NotificationAction::MoreInfo => self.more_info_message.clone(),
        }
    }

    fn invoke_action(
        &mut self,
        action: NotificationAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            NotificationAction::Primary => {
                let handler = self.primary_on_click.clone();
                if let Some(handler) = handler {
                    handler(window, cx);
                }
            }
            NotificationAction::Secondary => {
                let handler = self.secondary_on_click.clone();
                if let Some(handler) = handler {
                    handler(window, cx);
                }
            }
            NotificationAction::MoreInfo => {
                if let Some(url) = self.more_info_url.clone() {
                    cx.open_url(&url);
                }
            }
        }
        self.dismiss(cx);
    }

    fn present_actions(&self) -> Vec<NotificationAction> {
        let mut actions = Vec::new();
        if self.primary_message.is_some() {
            actions.push(NotificationAction::Primary);
        }
        if self.secondary_message.is_some() {
            actions.push(NotificationAction::Secondary);
        }
        if self.more_info_message.is_some() && self.more_info_url.is_some() {
            actions.push(NotificationAction::MoreInfo);
        }
        actions
    }
}

impl Render for MessageNotification {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self
            .auto_hide
            .as_mut()
            .is_some_and(|auto_hide| auto_hide.refresh_animation())
        {
            cx.emit(DismissEvent);
        }

        if self.needs_animation_frame() && !cx.reduce_motion() {
            window.request_animation_frame();
        }

        let opacity = self.opacity();
        let entity = window.current_view();
        let show_close_button = self.show_close_button;
        let balloon = self.render_balloon(window, cx);

        div()
            .id("message-notification-wrapper")
            .opacity(opacity)
            .when(show_close_button, |this| {
                this.on_modifiers_changed(move |_, _, cx| cx.notify(entity))
            })
            .child(balloon)
    }
}

impl MessageNotification {
    fn render_balloon(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Balloon {
        let has_auto_hide = self.auto_hide.is_some();
        let suppress = self.show_suppress_button && window.modifiers().shift;
        let entity = cx.entity();

        let titled = self.title.is_some();
        let main_content = if let Some(message) = &self.plain_message {
            let label = Label::new(message.clone());
            if titled {
                label.color(Color::Muted).into_any_element()
            } else {
                label.into_any_element()
            }
        } else if let Some(build_content) = &self.build_content {
            build_content(window, cx)
        } else {
            div().into_any_element()
        };
        let icon = match self.content_icon.zip(self.content_icon_color) {
            Some((icon, color)) => Icon::new(icon).color(color),
            None => severity_icon(Severity::Info, cx),
        };
        let message = v_flex().gap(px(4.)).child(main_content).when_some(
            self.secondary_content.clone(),
            |el, secondary| {
                el.child(
                    Label::new(secondary)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
            },
        );

        let mut balloon = Balloon::new(("notification-frame", entity.entity_id()), Severity::Info)
            .icon(icon)
            .when_some(self.title.clone(), |balloon, title| balloon.title(title))
            .message_element(message)
            .when_some(self.copy_text.clone(), |balloon, text| {
                balloon.header_button(
                    CopyButton::new("copy-notification-message", text)
                        .icon_size(IconSize::Medium)
                        .tooltip_label("Copy Message"),
                )
            })
            .when(self.show_close_button && suppress, |balloon| {
                balloon.header_button(
                    IconButton::new("suppress", IconName::Minimize)
                        .box_size(px(20.))
                        .corner_radius(px(10.))
                        .tooltip(|_window, cx| {
                            Tooltip::with_meta(
                                "Suppress",
                                Some(&SuppressNotification),
                                "Click to Close",
                                cx,
                            )
                        })
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SuppressEvent))),
                )
            })
            .when(self.show_close_button && !suppress, |balloon| {
                balloon.on_close(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            })
            .when(has_auto_hide, |balloon| {
                balloon.on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                    this.on_hover_changed(*hovered, cx);
                }))
            });

        let actions = self.present_actions();
        for action in actions.iter().take(BALLOON_MAX_VISIBLE_ACTIONS) {
            let Some(label) = self.action_label(*action) else {
                continue;
            };
            let action = *action;
            let entity = entity.clone();
            balloon = balloon.action(label, move |_, window, cx| {
                entity.update(cx, |this, cx| this.invoke_action(action, window, cx));
            });
        }

        balloon
    }
}

impl Component for MessageNotification {
    fn scope() -> ComponentScope {
        ComponentScope::Notification
    }

    fn description() -> &'static str {
        "A workspace notification that surfaces a message in a framed container, with an \
        optional title, secondary message, copy button, and primary/secondary action buttons."
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn preview(_window: &mut Window, cx: &mut App) -> AnyElement {
        let normal =
            cx.new(|cx| MessageNotification::new("A regular informational notification.", cx));

        let with_title = cx.new(|cx| {
            MessageNotification::new("Some informational content for the user.", cx)
                .with_title("Notification Title")
        });

        let with_primary_action = cx.new(|cx| {
            MessageNotification::new("A new version of Zed is available for download.", cx)
                .with_title("Update Available")
                .primary_message("Restart Now")
        });

        let with_end_icon_action = cx.new(|cx| {
            MessageNotification::new("Release notes for this version are available online.", cx)
                .with_title("What’s New")
                .primary_message("Read Release Notes")
        });

        // Mirrors the shape of notifications such as the keymap parse error: a long,
        // multi-line message followed by a primary action button. Useful for catching
        // regressions where the action row overlaps or is clipped by the content above.
        let with_long_content_and_action = cx.new(|cx| {
            let long_message = "Errors in user keymap file. In section with context = \
                \"Workspace\":\n\
                • In binding \"ctrl-r\", expected two-element array of [name, input], \
                found [\"editor::Apply\"].\n\
                • In binding \"ctrl-shift-r\", action \"editor::Reload\" is not registered.";
            MessageNotification::new(long_message, cx).primary_message("Open Keymap File")
        });

        struct PreviewError;
        impl WorkspaceError for PreviewError {
            fn primary_message(&self) -> SharedString {
                SharedString::new_static("Something went wrong while loading your project.")
            }

            fn primary_action(&self) -> ErrorAction {
                ErrorAction::dismiss()
            }

            fn secondary_message(&self) -> Option<SharedString> {
                Some(SharedString::new_static(
                    "Check your network connection and try again.",
                ))
            }
            fn severity(&self) -> ErrorSeverity {
                ErrorSeverity::Error
            }
        }
        let error_state = cx.new(|cx| MessageNotification::from_workspace_error(PreviewError, cx));

        let close_only =
            cx.new(|cx| MessageNotification::new("Default header with just a close button.", cx));

        let copy_and_close = cx.new(|cx| {
            let msg = SharedString::new_static("This message can be copied to the clipboard.");
            MessageNotification::new(msg.clone(), cx).copy_text(msg)
        });

        let no_close = cx.new(|cx| {
            MessageNotification::new("This notification can't be closed manually.", cx)
                .show_close_button(false)
        });

        // --- Workspace errors ---
        // These showcase common shapes of [`WorkspaceError`]. They are intentionally
        // [`ErrorSeverity::Critical`] so they never auto-dismiss in the preview, which
        // would otherwise make them disappear mid-inspection.

        struct BasicError;
        impl WorkspaceError for BasicError {
            fn primary_message(&self) -> SharedString {
                SharedString::new_static("Failed to save the file.")
            }
            fn primary_action(&self) -> ErrorAction {
                ErrorAction::dismiss()
            }
            fn severity(&self) -> ErrorSeverity {
                ErrorSeverity::Critical
            }
        }

        struct LanguageServerError;
        impl WorkspaceError for LanguageServerError {
            fn primary_message(&self) -> SharedString {
                SharedString::new_static(
                    "Error: Prepare rename via rust-analyzer failed: No references found at position",
                )
            }
            fn secondary_message(&self) -> Option<SharedString> {
                None
            }
            fn primary_action(&self) -> ErrorAction {
                ErrorAction::dismiss()
            }
            fn severity(&self) -> ErrorSeverity {
                ErrorSeverity::Critical
            }
        }

        // Mirrors the shape of [`super::super::PortalError`]: a critical error with a
        // documentation link as its primary action.
        struct PortalSetupError;
        impl WorkspaceError for PortalSetupError {
            fn primary_message(&self) -> SharedString {
                SharedString::new_static("Linux desktop portal initialization failed.")
            }
            fn secondary_message(&self) -> Option<SharedString> {
                Some(SharedString::new_static(
                    "Flint needs an xdg-desktop-portal implementation to open files.",
                ))
            }
            fn severity(&self) -> ErrorSeverity {
                ErrorSeverity::Critical
            }
            fn primary_action(&self) -> ErrorAction {
                ErrorAction::dismiss()
            }
        }

        // Has both a primary action (link) and a secondary action (dismiss), so the
        // preview exercises the full button row.
        struct UpdateRequiredError;
        impl WorkspaceError for UpdateRequiredError {
            fn primary_message(&self) -> SharedString {
                SharedString::new_static("An update is required to continue using Zed AI.")
            }
            fn severity(&self) -> ErrorSeverity {
                ErrorSeverity::Critical
            }
            fn primary_action(&self) -> ErrorAction {
                ErrorAction::dismiss()
            }
        }

        let basic_error = cx.new(|cx| MessageNotification::from_workspace_error(BasicError, cx));
        let detailed_error =
            cx.new(|cx| MessageNotification::from_workspace_error(LanguageServerError, cx));
        let docs_error =
            cx.new(|cx| MessageNotification::from_workspace_error(PortalSetupError, cx));
        let update_error =
            cx.new(|cx| MessageNotification::from_workspace_error(UpdateRequiredError, cx));

        let container = || div().w(px(440.));

        v_flex()
            .gap(px(24.))
            .p(px(16.))
            .children(vec![
                example_group_with_title(
                    "States",
                    vec![
                        single_example("Normal", container().child(normal).into_any_element()),
                        single_example(
                            "With Title",
                            container().child(with_title).into_any_element(),
                        ),
                        single_example(
                            "With Primary Action (start icon)",
                            container().child(with_primary_action).into_any_element(),
                        ),
                        single_example(
                            "With Primary Action (end icon)",
                            container().child(with_end_icon_action).into_any_element(),
                        ),
                        single_example(
                            "Long Content + Primary Action",
                            container()
                                .child(with_long_content_and_action)
                                .into_any_element(),
                        ),
                        single_example("Error", container().child(error_state).into_any_element()),
                    ],
                ),
                example_group_with_title(
                    "Header Actions (top right)",
                    vec![
                        single_example(
                            "Close Only",
                            container().child(close_only).into_any_element(),
                        ),
                        single_example(
                            "Copy + Close",
                            container().child(copy_and_close).into_any_element(),
                        ),
                        single_example("No Close", container().child(no_close).into_any_element()),
                    ],
                ),
                example_group_with_title(
                    "Workspace Errors",
                    vec![
                        single_example("Basic", container().child(basic_error).into_any_element()),
                        single_example(
                            "With Secondary Message",
                            container().child(detailed_error).into_any_element(),
                        ),
                        single_example(
                            "With Documentation Link",
                            container().child(docs_error).into_any_element(),
                        ),
                        single_example(
                            "With Primary + Secondary Action",
                            container().child(update_error).into_any_element(),
                        ),
                    ],
                ),
            ])
            .into_any_element()
    }
}
