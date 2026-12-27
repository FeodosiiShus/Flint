use super::*;
use ui::{ActionGroup, ActionGroupButton, RowTitle, SIDEBAR_INSET, TITLE_ROW_MIN_GAP};

/// What the panel beside the conversation of `view` shows: whether it is open, and whether its
/// file tree is.
pub(super) fn open_panels(view: &ThreadView, window: &Window, cx: &App) -> (bool, bool) {
    let tree_shown = view
        .review_panel()
        .is_some_and(|inspector| inspector.read(cx).shows_tree(window));
    (view.review_open, tree_shown)
}

/// The title and the actions take their presses, so that these neither move the window nor
/// count as a double click on its title bar.
fn keeps_the_window_still(part: gpui::Div) -> gpui::Div {
    part.on_mouse_down(MouseButton::Left, |_, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
}

fn named(name: &'static str, button: ActionGroupButton) -> gpui::Div {
    div().debug_selector(move || name.into()).child(button)
}

impl AgentsWindow {
    pub(super) fn render_title_row(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = self.render_session_title(cx);
        let actions = self.render_session_actions(window, cx);
        let sidebar_width = (!self.sidebar_hidden).then(|| self.fitted_sidebar_width(window, cx));
        h_flex()
            .debug_selector(|| "agents-title-row".into())
            .relative()
            .flex_none()
            .w_full()
            .h(platform_title_bar::title_bar_extent(window, cx))
            .pr(SIDEBAR_INSET)
            .opacity(ui::frame_content_opacity(window.is_window_active()))
            .child(
                h_flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .pl(window_controls_inset(window))
                    .gap_1()
                    .when_some(sidebar_width, |this, width| this.w(width))
                    .child(self.render_toggle_sidebar_button(cx))
                    .child(Self::render_new_session_button(cx)),
            )
            .child(
                div()
                    .flex_initial()
                    .min_w_0()
                    // As far in as the conversation below: the window's padding and the gap beside
                    // the sidebar.
                    .pl(IslandMetrics::current(cx).column_gap * 2.)
                    .child(title),
            )
            .child(div().flex_1().min_w(TITLE_ROW_MIN_GAP))
            .child(actions)
    }

    fn render_session_title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = match self.active_session() {
            Some(session) => {
                let (folder, branch) = session.shown_checkout();
                Some((session.harness.icon(), session.title(cx), folder, branch))
            }
            None => self
                .active_session
                .and_then(|id| self.store.read(cx).entry(id))
                .map(|stored| {
                    (
                        stored.harness.icon(),
                        stored.display_title(),
                        stored.project.as_ref(),
                        stored.branch.clone(),
                    )
                }),
        };
        let title = match session {
            Some((icon, title, project, branch)) => {
                let full_title = title.clone();
                let location = SharedString::from(folder_and_branch(project, branch.as_ref()));
                RowTitle::new("agents-session-title", icon, title)
                    .toggle_state(self.session_switcher.is_some())
                    .tooltip(move |_, cx| {
                        Tooltip::with_meta(full_title.clone(), None, location.clone(), cx)
                    })
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(ToggleSessionSwitcher::default()), cx)
                    })
            }
            None => RowTitle::new("agents-session-title", IconName::Terminal, "No session")
                .disabled(true),
        };
        keeps_the_window_still(h_flex())
            .debug_selector(|| "agents-session-header".into())
            .min_w_0()
            .child(title)
    }

    fn render_session_actions(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let disabled = self.active_session.is_none();
        // While a session is read, the buttons look as they did, but do nothing: what is on screen
        // is another session.
        let session = self.content_session().filter(|_| !disabled);
        let view = self
            .active_session()
            .map(|session| session.view.downgrade());
        let changed_files =
            session.map_or(0, |session| session.thread.read(cx).changed_file_count());
        let (review_open, tree_shown) = session.map_or((false, false), |session| {
            open_panels(session.view.read(cx), window, cx)
        });
        let button = |name: &'static str, icon, label: &'static str| {
            ActionGroupButton::new(name, icon, label).disabled(disabled)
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
        let browse = button("browse-session-files", IconName::FolderOpen, "Browse Files")
            .toggle_state(tree_shown && review_open)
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
        keeps_the_window_still(div())
            .debug_selector(|| "agents-session-actions".into())
            .flex_none()
            .child(
                ActionGroup::new()
                    .child(named("toggle-review", review))
                    .child(named("browse-session-files", browse))
                    .child(named("open-session-folder", open))
                    .line()
                    .child(named("close-session", close)),
            )
    }
}

#[cfg(test)]
mod tests;
