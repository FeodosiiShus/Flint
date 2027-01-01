use super::*;
use crate::thread::{ChangesRange, ChangesState};

fn branch_commit_label(commits: usize, branch: Option<&str>) -> SharedString {
    let count = if commits == 1 {
        "1 commit".to_string()
    } else {
        format!("{commits} commits")
    };
    SharedString::from(match branch {
        Some(branch) => format!("{count} on {branch}"),
        None => count,
    })
}

/// Tab moves to the next tab stop anywhere in the changes view, so a saved
/// note's Edit and Delete are reachable from the diff and from each other.
fn tab_capture(this: gpui::Div) -> gpui::Div {
    this.capture_action(|_: &editor::actions::Tab, window, cx| {
        window.focus_next(cx);
        cx.stop_propagation();
    })
    .capture_action(|_: &editor::actions::Backtab, window, cx| {
        window.focus_prev(cx);
        cx.stop_propagation();
    })
}

struct EmptyChangesInfo<'a> {
    range: ChangesRange,
    commits: usize,
    branch: Option<&'a str>,
}

fn empty_title_detail(
    state: &ChangesState,
    info: EmptyChangesInfo<'_>,
) -> Option<(SharedString, SharedString)> {
    let EmptyChangesInfo {
        range,
        commits,
        branch,
    } = info;
    Some(match state {
        ChangesState::Reading => return None,
        ChangesState::NoRepository => (
            SharedString::new_static("No Git repository"),
            SharedString::new_static("Changes are shown for folders in a Git repository."),
        ),
        ChangesState::Failed(error) => (
            SharedString::new_static("Git could not read the changes"),
            error.clone(),
        ),
        ChangesState::Read => match range {
            ChangesRange::Uncommitted if commits > 0 => (
                SharedString::new_static("No uncommitted changes"),
                branch_commit_label(commits, branch),
            ),
            ChangesRange::Branch => (
                SharedString::new_static("No branch changes"),
                SharedString::new_static("Changes since the branch left its base show here."),
            ),
            ChangesRange::Uncommitted => (
                SharedString::new_static("No uncommitted changes"),
                SharedString::new_static("Changed files show here until they are committed."),
            ),
        },
    })
}

impl Inspector {
    fn range_choice(
        &self,
        range: ChangesRange,
        label: &'static str,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.session.thread.read(cx).changes_range() == range;
        let thread = self.session.thread.clone();
        named(
            selector,
            Button::new(selector, label)
                .style(ButtonStyle::Ghost)
                .toggle_state(selected)
                .selected_style(ButtonStyle::Filled)
                .on_click(cx.listener(move |_, _, _, cx| {
                    thread.update(cx, |thread, cx| thread.set_changes_range(range, cx));
                })),
        )
        .into_any_element()
    }

    fn empty_changes(&self, cx: &mut Context<Self>) -> Option<EmptyState> {
        let thread = self.session.thread.clone();
        let (state, range, commits, branch) = {
            let thread = thread.read(cx);
            (
                thread.changes_state().clone(),
                thread.changes_range(),
                thread.branch_commit_count(),
                thread.branch_name().cloned(),
            )
        };
        let is_read = state == ChangesState::Read;
        let (title, detail) = empty_title_detail(
            &state,
            EmptyChangesInfo {
                range,
                commits,
                branch: branch.as_deref(),
            },
        )?;
        let empty = EmptyState::new(IconName::FileDiff, title).detail(detail);
        if is_read && range == ChangesRange::Uncommitted && commits > 0 {
            let action = named(
                "changes-show-branch",
                Button::new("changes-show-branch", "Show Branch Changes")
                    .style(ButtonStyle::Secondary)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        thread.update(cx, |thread, cx| {
                            thread.set_changes_range(ChangesRange::Branch, cx);
                        });
                    })),
            );
            Some(empty.action(action))
        } else {
            Some(empty)
        }
    }

    pub(crate) fn render_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self.total_line_counts();
        let directory = self.session.directory.clone();
        let changes_view = self.folder.view.read(cx);
        let editor = changes_view.editor().clone();
        let has_files = changes_view.has_files();
        let notes_count = changes_view
            .diff_notes
            .notes
            .iter()
            .filter(|note| {
                note.editor.is_none()
                    || note
                        .editor
                        .as_ref()
                        .is_some_and(|editor| !editor.read(cx).text(cx).trim().is_empty())
            })
            .count();
        let send_notes_label = if notes_count == 1 {
            "Send 1 Note".to_string()
        } else {
            format!("Send {notes_count} Notes")
        };
        let state = self.session.thread.read(cx).changes_state().clone();
        let shows_files_changed =
            !self.folder.changes.is_empty() || !matches!(state, ChangesState::Reading);
        let error_line = if let ChangesState::Failed(error) = &state
            && !self.folder.changes.is_empty()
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
                        Label::new(files_changed_label(self.folder.changes.len()))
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
            .when(notes_count > 0, |header| {
                header.child(named(
                    "inspector-send-notes",
                    Button::new("inspector-send-notes", send_notes_label)
                        .style(ButtonStyle::Ghost)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.send_diff_notes(window, cx);
                        })),
                ))
            })
            .child(div().flex_1().min_w_0())
            .when(!self.folder.changes.is_empty(), |header| {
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

        let range_row = h_flex()
            .w_full()
            .min_w_0()
            .flex_none()
            .px(px(8.))
            .pb(px(4.))
            .gap(px(4.))
            .child(self.range_choice(
                ChangesRange::Uncommitted,
                "Uncommitted",
                "changes-range-uncommitted",
                cx,
            ))
            .child(self.range_choice(ChangesRange::Branch, "Branch", "changes-range-branch", cx));

        let outdated = self.outdated_note_rows(cx);

        let changes = if self.folder.changes.is_empty() {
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

        tab_capture(v_flex())
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(range_row)
            .child(div().w_full().flex_none().px(px(8.)).child(header))
            .children(outdated)
            .children(error_line)
            .child(self.changes_container(changes))
            .into_any_element()
    }
    fn changes_container(&self, changes: AnyElement) -> AnyElement {
        div()
            .id("inspector-changes")
            .debug_selector(|| "inspector-changes".into())
            .relative()
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(changes)
            .into_any_element()
    }
}
