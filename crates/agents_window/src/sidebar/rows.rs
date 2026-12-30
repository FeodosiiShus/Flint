use ui::{
    ActivityIndicator, ThreadItem, ThreadItemWorktreeInfo, ToolbarWidgetColors, WorktreeKind,
};

use super::session_icon;

use super::*;

/// The field above a list that searches it. `clear` shows while something is typed.
pub(crate) fn search_field(
    editor: &Entity<Editor>,
    clear: Option<CloseButton>,
    window: &Window,
    cx: &App,
) -> Div {
    let is_focused = editor.focus_handle(cx).is_focused(window);
    ui::field(cx)
        .h(ui::SEARCH_FIELD_HEIGHT)
        .when(is_focused, |this| {
            this.child(ui::field_focus_ring(
                ("search-field-focus", editor.entity_id()),
                ui::GLASS_RADIUS_MEDIUM,
                gpui::transparent_black(),
                cx,
            ))
        })
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Medium)
                .color(Color::Placeholder),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(text_field(editor, AgentText::Body, cx)),
        )
        .when(!editor.read(cx).text(cx).trim().is_empty(), |this| {
            this.children(clear)
        })
}

/// The fills of the sidebar's rows. The active session is marked in the colour of a control in
/// use rather than of a selection, since the keyboard is in the session and not in the list.
pub(crate) fn row_fills(cx: &App) -> ToolbarWidgetColors {
    ui::window_fills(cx)
}

/// What every list of sessions shows about one of them.
pub(crate) fn session_item(
    id: impl Into<ElementId>,
    session: &SessionSummary,
    worktree_highlight_positions: Vec<usize>,
) -> ThreadItem {
    let worktrees = session
        .worktree
        .iter()
        .map(|worktree| ThreadItemWorktreeInfo {
            worktree_name: worktree_label::folder_beside_branch(
                &worktree.name,
                worktree.branch.as_deref(),
            ),
            branch_name: worktree.branch.clone(),
            full_path: worktree.full_path.clone(),
            highlight_positions: worktree_highlight_positions.clone(),
            kind: WorktreeKind::Linked,
        })
        .collect();
    ThreadItem::new(id, session.title.clone())
        .rounded(true)
        // Rows lie on glass or over a picture, so a long title is cut short like the project
        // panel's instead of fading into a solid colour.
        .base_bg(gpui::transparent_black())
        .icon(session_icon::icon_for_session(session.id))
        .status(session.status)
        .worktrees(worktrees)
        .when(
            session.lines_added > 0 || session.lines_removed > 0,
            |this| {
                this.added(session.lines_added)
                    .removed(session.lines_removed)
            },
        )
}

/// The glyph the title bar's project tabs show for the same activity.
pub(crate) fn render_activity(id: ThreadId, activity: ActivityIndicatorKind) -> impl IntoElement {
    let label = match activity {
        ActivityIndicatorKind::Running => "snake",
        ActivityIndicatorKind::Completed => "completed",
        ActivityIndicatorKind::NeedsAttention => "attention",
        ActivityIndicatorKind::Failed => "failed",
        ActivityIndicatorKind::Closed => "closed",
    };
    div()
        .debug_selector(move || format!("agent-session-{label}-{id}"))
        .map(|this| match activity {
            ActivityIndicatorKind::Running => this.child(ring::turning_ring_place()),
            ActivityIndicatorKind::Completed
            | ActivityIndicatorKind::NeedsAttention
            | ActivityIndicatorKind::Failed
            | ActivityIndicatorKind::Closed => {
                this.child(ActivityIndicator::new(activity).size(IconSize::Medium))
            }
        })
}
