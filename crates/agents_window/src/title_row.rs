use super::*;
use ui::{
    ActionGroup, ActionGroupButton, RowTitle, TITLE_ROW_EDGE_PADDING, TITLE_ROW_MIN_GAP, Tooltip,
};

/// What the panel beside the conversation of `view` shows: whether it is open, and whether the
/// folder's files are in it.
pub(super) fn open_panels(view: &ThreadView, _window: &Window, cx: &App) -> (bool, bool) {
    (view.review_open, view.shows_files_now(cx))
}

/// The title and the actions take their presses, so that these neither move the window nor
/// count as a double click on its title bar.
fn keeps_the_window_still(part: gpui::Div) -> gpui::Div {
    part.on_mouse_down(MouseButton::Left, |_, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
}

/// A button before the title, as large as those of the code window.
fn sidebar_button(id: &'static str, icon: IconName, cx: &App) -> IconButton {
    ui::tab_row_button(IconButton::new(id, icon).icon_size(IconSize::Medium), cx)
}

fn named(name: &'static str, button: ActionGroupButton) -> gpui::Div {
    div().debug_selector(move || name.into()).child(button)
}

impl AgentsWindow {
    /// Brings the sidebar's showing in line with the window's width, for the frame being drawn.
    /// Returns whether it stands beside the session.
    pub(super) fn sync_sidebar_showing(&mut self, width: Pixels, cx: &mut Context<Self>) -> bool {
        let beside = self.sidebar_beside(width, cx);
        if beside || width >= self.beside_width(cx) && self.sidebar_hidden {
            // The window fits both beside each other: the list stands as it was left.
            self.sidebar_overlay_open = false;
        }
        self.sidebar_width_at_last_frame = width;
        self.sidebar_presence.sync(
            beside || self.sidebar_overlay_open,
            SurfaceMotion::side_panel(PanelEdge::Left),
            cx,
        );
        beside
    }

    /// The narrowest window that holds the narrowest sidebar and the session beside each other.
    fn beside_width(&self, cx: &App) -> Pixels {
        let metrics = IslandMetrics::current(cx);
        metrics.column_gap * 2. + metrics.gap + MIN_SIDEBAR_WIDTH + MIN_CONTENT_WIDTH
    }

    /// Whether the sidebar stands beside the session: turned on, and the window has room.
    pub(super) fn sidebar_beside(&self, width: Pixels, cx: &App) -> bool {
        !self.sidebar_hidden && width >= self.beside_width(cx)
    }

    /// Whether the list can be seen at this width: beside the session, or covering it in a
    /// narrow window.
    pub(super) fn sidebar_shown_at(&self, width: Pixels, cx: &App) -> bool {
        self.sidebar_beside(width, cx) || self.sidebar_overlay_open
    }

    /// Whether the list can be seen at the width of the frame last drawn. For code that runs
    /// between frames and has no window at hand.
    pub(super) fn sidebar_shown_now(&self, cx: &App) -> bool {
        self.sidebar_shown_at(self.sidebar_width_at_last_frame, cx)
    }

    /// The sidebar's width now: what the user chose, as long as the window has room for it.
    pub(super) fn fitted_sidebar_width_at(&self, width: Pixels, cx: &App) -> Pixels {
        let metrics = IslandMetrics::current(cx);
        let room = width - metrics.column_gap * 2. - metrics.gap - MIN_CONTENT_WIDTH;
        self.sidebar_width
            .unwrap_or(DEFAULT_SIDEBAR_WIDTH)
            .min(MAX_SIDEBAR_WIDTH)
            .min(room)
            .max(MIN_SIDEBAR_WIDTH)
    }

    /// Where the list starts that lies over the session: at the session's edge in a narrow
    /// window, and where it stood beside the session while it fades out of a wide one.
    pub(super) fn covering_sidebar_left(&self, width: Pixels, cx: &App) -> Pixels {
        let metrics = IslandMetrics::current(cx);
        if width >= self.beside_width(cx) {
            metrics.column_gap
        } else {
            metrics.gap
        }
    }

    pub(super) fn toggle_sidebar_for_width(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if width >= self.beside_width(cx) {
            self.sidebar_hidden = !self.sidebar_hidden;
            if self.sidebar_hidden {
                remember(SIDEBAR_HIDDEN_KEY.to_string(), "true".to_string(), cx);
                if self.sidebar.focus_handle(cx).contains_focused(window, cx) {
                    window.focus(&self.focus_handle(cx), cx);
                }
            } else {
                forget(SIDEBAR_HIDDEN_KEY.to_string(), cx);
            }
            self.sidebar_overlay_open = false;
        } else {
            self.sidebar_overlay_open = !self.sidebar_overlay_open;
            if !self.sidebar_overlay_open
                && self.sidebar.focus_handle(cx).contains_focused(window, cx)
            {
                window.focus(&self.focus_handle(cx), cx);
            }
        }
        self.sync_sidebar(cx);
        cx.notify();
    }

    /// The width beside the sidebar.
    pub(super) fn content_width(&self, window: &Window, cx: &App) -> Pixels {
        let metrics = IslandMetrics::current(cx);
        let (left, beside_sidebar) = if !self.sidebar_beside(window.viewport_size().width, cx) {
            (metrics.gap, px(0.))
        } else {
            (
                metrics.column_gap,
                self.fitted_sidebar_width_at(window.viewport_size().width, cx) + metrics.column_gap,
            )
        };
        (window.viewport_size().width - left - metrics.gap - beside_sidebar).max(px(0.))
    }

    fn render_toggle_sidebar_button(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hides = self.sidebar_shown_at(window.viewport_size().width, cx);
        let (name, icon, tooltip) = if !hides {
            (
                "show-agents-sidebar",
                IconName::ThreadsSidebarLeftClosed,
                "Show Sidebar",
            )
        } else {
            (
                "hide-agents-sidebar",
                IconName::ThreadsSidebarLeftOpen,
                "Hide Sidebar",
            )
        };
        let wants_attention = !hides && self.hidden_sidebar_wants_attention;
        div().debug_selector(move || name.into()).flex_none().child(
            sidebar_button(name, icon, cx)
                .when(wants_attention, |this| {
                    this.indicator(Indicator::dot().color(Color::Accent))
                })
                .tooltip(Tooltip::for_action_title(tooltip, &ToggleSidebar))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_sidebar(&ToggleSidebar, window, cx)
                })),
        )
    }

    fn render_new_session_button(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "new-agent-session".into())
            .flex_none()
            .child(
                sidebar_button("new-agent-session", IconName::Plus, cx)
                    .tooltip(Tooltip::for_action_title("New Session", &NewSession))
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.new_session(&NewSession, window, cx)
                        }),
                    ),
            )
    }

    pub(super) fn render_title_row(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = self.render_session_title(cx);
        let actions = self.render_session_actions(cx);
        let gap = IslandMetrics::current(cx).column_gap;
        let sidebar_width = self
            .sidebar_beside(window.viewport_size().width, cx)
            .then(|| self.fitted_sidebar_width_at(window.viewport_size().width, cx) + gap * 2.);
        h_flex()
            .debug_selector(|| "agents-title-row".into())
            .relative()
            .flex_none()
            .w_full()
            .h(platform_title_bar::title_bar_extent(window, cx))
            .pr(TITLE_ROW_EDGE_PADDING)
            .opacity(ui::frame_content_opacity(window.is_window_active()))
            .child(
                h_flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .pl(design::window_controls_inset(window))
                    .pr(gap * 2.)
                    .gap(ui::TITLE_ROW_BUTTON_GAP)
                    .when_some(sidebar_width, |this, width| this.w(width))
                    .child(self.render_toggle_sidebar_button(window, cx))
                    .child(Self::render_new_session_button(cx)),
            )
            .children(title.map(|title| {
                div()
                    .flex_initial()
                    .min_w_0()
                    // As far in as the conversation below: the window's padding and the gap beside
                    // the sidebar.
                    .pl(TITLE_ROW_EDGE_PADDING)
                    .child(title)
            }))
            .child(div().flex_1().min_w(TITLE_ROW_MIN_GAP))
            .children(actions)
    }

    /// Nothing on the start page, where no session is chosen.
    fn render_session_title(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (icon, title, project, branch, harness) = match self.active_session() {
            Some(session) => {
                let (folder, branch) = session.shown_checkout();
                (
                    session.harness.icon(),
                    session.title(cx),
                    folder,
                    branch,
                    session.harness,
                )
            }
            None => {
                let stored = self.store.read(cx).entry(self.active_session?)?;
                (
                    stored.harness.icon(),
                    stored.display_title(),
                    stored.project.as_ref(),
                    stored.branch.clone(),
                    stored.harness,
                )
            }
        };
        let full_title = title.clone();
        let agent = harness.name();
        let location = SharedString::from(folder_and_branch(project, branch.as_ref()));
        let meta = SharedString::from(format!("{agent} · {location}"));
        let title = RowTitle::new("agents-session-title", icon, title)
            .detail(agent)
            .detail_selector("agents-session-agent")
            .aria_label(format!("{full_title}, {agent}"))
            .toggle_state(self.session_switcher.is_some())
            .tooltip(move |_, cx| Tooltip::with_meta(full_title.clone(), None, meta.clone(), cx))
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(ToggleSessionSwitcher::default()), cx)
            });
        Some(
            keeps_the_window_still(h_flex())
                .debug_selector(|| "agents-session-header".into())
                .min_w_0()
                .child(title),
        )
    }

    fn render_session_actions(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        self.active_session?;
        // While a session is read, the buttons look as they did, but do nothing: what is on screen
        // is another session.
        let session = self.content_session();
        let view = self
            .active_session()
            .map(|session| session.view.downgrade());
        let changed_files =
            session.map_or(0, |session| session.thread.read(cx).changed_file_count());
        let review_open = session.is_some_and(|session| session.view.read(cx).review_open);
        let files_shown = session.is_some_and(|it| it.view.read(cx).shows_files(cx));
        let button = |name: &'static str, icon, label: &'static str| {
            ActionGroupButton::new(name, icon, label)
        };
        let review = button("toggle-review", IconName::FileDiff, "Review Changes")
            .count(changed_files)
            .toggle_state(review_open)
            .tooltip(Tooltip::for_action_title("Review Changes", &ToggleReview))
            .on_click({
                let view = view.clone();
                move |_, window, cx| {
                    let Some(view) = &view else { return };
                    view.update(cx, |view, cx| view.toggle_review(&ToggleReview, window, cx))
                        .ok();
                }
            });
        let browse = button("browse-session-files", IconName::Folder, "Browse Files")
            .toggle_state(files_shown)
            .tooltip(Tooltip::text("Browse Files"))
            .on_click(move |_, window, cx| {
                let Some(view) = &view else { return };
                view.update(cx, |view, cx| view.browse_files(window, cx))
                    .ok();
            });
        let open = button(
            "open-session-folder",
            IconName::ArrowUpRight,
            "Open in Editor",
        )
        .tooltip(Tooltip::for_action_title(
            "Open in Editor",
            &OpenSessionFolder,
        ))
        .on_click(cx.listener(|this, _, window, cx| {
            this.open_session_folder(&OpenSessionFolder, window, cx)
        }));
        let close = button("close-session", IconName::Close, "Stop and close session")
            .tooltip(Tooltip::for_action_title(
                "Stop and Close Session",
                &CloseSession,
            ))
            .on_click(
                cx.listener(|this, _, window, cx| this.close_session(&CloseSession, window, cx)),
            );
        let actions = ActionGroup::new()
            .child(named("toggle-review", review))
            .child(named("browse-session-files", browse))
            .child(named("open-session-folder", open))
            .child(named("close-session", close));
        Some(
            keeps_the_window_still(div())
                .debug_selector(|| "agents-session-actions".into())
                .flex_none()
                .child(actions),
        )
    }
}

#[cfg(test)]
mod tests;
