use super::*;
use crate::thread::ChangesState;

impl Inspector {
    fn empty_changes(&self, cx: &App) -> Option<EmptyState> {
        let (title, detail) = match self.thread.read(cx).changes_state() {
            ChangesState::Reading => return None,
            ChangesState::NoRepository => (
                "No Git repository",
                SharedString::new_static("Changes are shown for folders in a Git repository."),
            ),
            ChangesState::Failed(error) => ("Git could not read the changes", error.clone()),
            ChangesState::Read => (
                "No uncommitted changes",
                SharedString::new_static("Changed files show here until they are committed."),
            ),
        };
        Some(EmptyState::new(IconName::FileDiff, title).detail(detail))
    }

    pub(crate) fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self.total_line_counts();
        let directory = self.directory.clone();
        let changes_view = self.changes_view.read(cx);
        let editor = changes_view.editor().clone();
        let has_files = changes_view.has_files();
        let state = self.thread.read(cx).changes_state().clone();
        let shows_files_changed =
            !self.changes.is_empty() || !matches!(state, ChangesState::Reading);
        let error_line = if let ChangesState::Failed(error) = &state
            && !self.changes.is_empty()
        {
            Some(super::messages::tree_message(
                SharedString::from(format!("Git could not read the changes: {error}")),
                0,
            ))
        } else {
            None
        };
        let header = h_flex()
            .debug_selector(|| "inspector-changes-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .h(LIST_ROW_HEIGHT)
            .px(px(8.))
            .items_center()
            .gap(px(4.))
            .when(shows_files_changed, |header| {
                header.child(
                    div().min_w_0().flex_shrink(1000.).overflow_hidden().child(
                        Label::new(files_changed_label(self.changes.len()))
                            .size(LabelSize::Default)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
            })
            .children(counts.map(|(added, removed)| {
                div()
                    .min_w_0()
                    .flex_shrink(10.)
                    .overflow_hidden()
                    .child(line_counts(added, removed))
            }))
            .child(div().flex_1().min_w_0())
            .when(!self.changes.is_empty(), |header| {
                header
                    .child(div().flex_none().child(self.change_controls(&editor, cx)))
                    .child(
                        div()
                            .flex_none()
                            .child(self.diff_style_controls(&editor, cx)),
                    )
            })
            .child(
                div().flex_none().child(named(
                    "inspector-worktree-changes",
                    IconButton::new("inspector-worktree-changes", IconName::ArrowUpRight)
                        .shape(IconButtonShape::Square)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Uncommitted Changes in Flint"))
                        .on_click(move |_, window, cx| {
                            open_in_editor::show_uncommitted_changes(directory.clone(), window, cx);
                        }),
                )),
            );

        let changes = if self.changes.is_empty() {
            div()
                .debug_selector(|| "inspector-changes-empty".into())
                .size_full()
                .children(self.empty_changes(cx))
                .into_any_element()
        } else {
            div()
                .debug_selector(|| "inspector-changes-document".into())
                .size_full()
                .when(has_files, |document| document.child(editor))
                .into_any_element()
        };

        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(div().w_full().flex_none().px(px(8.)).child(header))
            .children(error_line)
            .child(
                div()
                    .id("inspector-changes")
                    .debug_selector(|| "inspector-changes".into())
                    .relative()
                    .w_full()
                    .min_w_0()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(changes),
            )
            .into_any_element()
    }
}
