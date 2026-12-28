use git::repository::CommitSummary;
use gpui::{
    AnyElement, App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, IntoElement,
    ListSizingBehavior, Render, SharedString, Window, uniform_list,
};
use menu::{Cancel, Confirm};
use ui::{
    Button, ButtonSize, ButtonStyle, Checkbox, DIALOG_METRICS, DialogWidth, GLASS_RADIUS_MEDIUM,
    ListItem, ListItemSpacing, Modal, ModalFooter, ModalHeader, flat_card_fill, prelude::*,
};
use workspace::ModalView;

const SHORT_SHA_LENGTH: usize = 8;
const COMMIT_ROW_HEIGHT: f32 = 28.;
const COMMIT_WELL_PADDING: f32 = 4.;

pub type DeleteRemoteConfirm = Box<dyn FnOnce(bool, &mut Window, &mut App)>;
pub type RestoreBranchConfirm = Box<dyn FnOnce(&mut Window, &mut App)>;

pub fn short_sha(sha: &str) -> &str {
    sha.get(..SHORT_SHA_LENGTH).unwrap_or(sha)
}

pub fn tracking_branches_label(tracking_branches: &[SharedString]) -> Option<String> {
    match tracking_branches {
        [] => None,
        [only] => Some(format!("Delete tracking local branch {only} as well")),
        _ => Some("Delete tracking local branches:".to_string()),
    }
}

pub fn delete_remote_branches_title(count: usize) -> &'static str {
    if count == 1 {
        "Delete Remote Branch"
    } else {
        "Delete Remote Branches"
    }
}

pub fn delete_remote_branches_question(remote_branches: &[SharedString]) -> String {
    let noun = if remote_branches.len() == 1 {
        "branch"
    } else {
        "branches"
    };
    let names = remote_branches
        .iter()
        .map(|name| name.as_ref())
        .collect::<Vec<_>>()
        .join(", ");
    format!("Delete remote {noun} {names}?")
}

pub fn delete_remote_branches_button(count: usize) -> &'static str {
    if count == 1 { "Delete" } else { "Delete All" }
}

pub fn unmerged_commits_description(branch: &str, base: &str, has_commits: bool) -> Vec<String> {
    if has_commits {
        vec![
            format!("The branch {branch} was not fully merged to {base}."),
            "Below is the list of unmerged commits.".to_string(),
        ]
    } else {
        vec![format!("All commits from branch {branch} were merged")]
    }
}

pub fn render_commit_list(
    id: &'static str,
    commits: &[CommitSummary],
    empty_message: &'static str,
    max_rows: usize,
    cx: &mut App,
) -> AnyElement {
    if commits.is_empty() {
        return Label::new(empty_message)
            .color(Color::Muted)
            .into_any_element();
    }

    let max_height = px(COMMIT_WELL_PADDING * 2. + max_rows as f32 * COMMIT_ROW_HEIGHT);
    let commits = commits.to_vec();
    v_flex()
        .w_full()
        .max_h(max_height)
        .debug_selector(move || id.to_string())
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(flat_card_fill(cx))
        .overflow_hidden()
        .child(
            uniform_list(id, commits.len(), move |range, _window, cx| {
                range
                    .filter_map(|index| commits.get(index).map(|commit| (index, commit)))
                    .map(|(index, commit)| {
                        ListItem::new((id, index))
                            .spacing(ListItemSpacing::Dense)
                            .selectable(false)
                            .horizontal_padding(px(8.), px(8.))
                            .start_slot(
                                Icon::new(IconName::GitCommit)
                                    .size(IconSize::Medium)
                                    .color(Color::Muted),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .gap(px(8.))
                                    .child(
                                        Label::new(short_sha(&commit.sha).to_string())
                                            .size(LabelSize::Small)
                                            .color(Color::Placeholder)
                                            .buffer_font(cx),
                                    )
                                    .child(Label::new(commit.subject.clone()).truncate().flex_1())
                                    .child(
                                        Label::new(commit.author_name.clone())
                                            .size(LabelSize::Small)
                                            .color(Color::Placeholder)
                                            .flex_none(),
                                    ),
                            )
                    })
                    .collect::<Vec<_>>()
            })
            .with_sizing_behavior(ListSizingBehavior::Infer)
            .w_full()
            .max_h(max_height)
            .px(px(COMMIT_WELL_PADDING))
            .py(px(COMMIT_WELL_PADDING)),
        )
        .into_any_element()
}

pub struct DeleteRemoteBranchDialog {
    remote_branches: Vec<SharedString>,
    tracking_branches: Vec<SharedString>,
    delete_tracking_branches: bool,
    on_confirm: Option<DeleteRemoteConfirm>,
    focus_handle: FocusHandle,
}

impl DeleteRemoteBranchDialog {
    pub fn new(
        remote_branches: Vec<SharedString>,
        tracking_branches: Vec<SharedString>,
        on_confirm: DeleteRemoteConfirm,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            remote_branches,
            tracking_branches,
            delete_tracking_branches: false,
            on_confirm: Some(on_confirm),
            focus_handle: cx.focus_handle(),
        }
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(on_confirm) = self.on_confirm.take() {
            on_confirm(self.delete_tracking_branches, window, cx);
        }
        cx.emit(DismissEvent);
    }

    pub fn remote_branches(&self) -> &[SharedString] {
        &self.remote_branches
    }

    pub fn tracking_branches(&self) -> &[SharedString] {
        &self.tracking_branches
    }

    #[cfg(test)]
    pub(crate) fn set_delete_tracking_branches(&mut self, delete: bool) {
        self.delete_tracking_branches = delete;
    }

    #[cfg(test)]
    pub(crate) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(&Confirm, window, cx);
    }

    fn render_tracking_option(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = tracking_branches_label(&self.tracking_branches)?;
        let lists_branches = self.tracking_branches.len() > 1;
        let checkbox = Checkbox::new(
            "delete-tracking-local-branches",
            self.delete_tracking_branches.into(),
        )
        .label(label)
        .on_click(cx.listener(|this, state: &ToggleState, _window, cx| {
            this.delete_tracking_branches = state.selected();
            cx.notify();
        }));

        Some(
            v_flex()
                .w_full()
                .child(h_flex().h(px(28.)).items_center().child(checkbox))
                .when(lists_branches, |this| {
                    this.children(self.tracking_branches.iter().map(|branch| {
                        h_flex().pl(px(24.)).child(
                            Label::new(branch.clone())
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                    }))
                })
                .into_any_element(),
        )
    }
}

impl EventEmitter<DismissEvent> for DeleteRemoteBranchDialog {}

impl ModalView for DeleteRemoteBranchDialog {}

impl Focusable for DeleteRemoteBranchDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DeleteRemoteBranchDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tracking_option = self.render_tracking_option(cx);

        v_flex()
            .key_context("DeleteRemoteBranchDialog")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::cancel))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("delete-remote-branch-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(delete_remote_branches_title(self.remote_branches.len()))
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(Label::new(delete_remote_branches_question(
                                &self.remote_branches,
                            )))
                            .children(tracking_option),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("delete-remote-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .tab_index(0isize)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(DismissEvent);
                                    })),
                            )
                            .end_button(
                                Button::new(
                                    "delete-remote-confirm",
                                    delete_remote_branches_button(self.remote_branches.len()),
                                )
                                .size(ButtonSize::Medium)
                                .style(ButtonStyle::Danger)
                                .tab_index(1isize)
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.confirm(&Confirm, window, cx);
                                    },
                                )),
                            ),
                    ),
            )
    }
}

pub struct UnmergedCommitsDialog {
    branch: SharedString,
    base: SharedString,
    commits: Vec<CommitSummary>,
    on_restore: Option<RestoreBranchConfirm>,
    focus_handle: FocusHandle,
}

impl UnmergedCommitsDialog {
    pub fn new(
        branch: SharedString,
        base: SharedString,
        commits: Vec<CommitSummary>,
        on_restore: RestoreBranchConfirm,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            branch,
            base,
            commits,
            on_restore: Some(on_restore),
            focus_handle: cx.focus_handle(),
        }
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    // IntelliJ makes Cancel the default button of this dialog, so Enter closes it.
    fn confirm(&mut self, _: &Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(on_restore) = self.on_restore.take() {
            on_restore(window, cx);
        }
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for UnmergedCommitsDialog {}

impl ModalView for UnmergedCommitsDialog {}

impl Focusable for UnmergedCommitsDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for UnmergedCommitsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("UnmergedCommitsDialog")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("unmerged-commits-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline("Branch Was Not Fully Merged")
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(
                                v_flex().children(
                                    unmerged_commits_description(
                                        &self.branch,
                                        &self.base,
                                        !self.commits.is_empty(),
                                    )
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, line)| {
                                        Label::new(line)
                                            .when(index > 0, |label| label.color(Color::Muted))
                                    }),
                                ),
                            )
                            .when(!self.commits.is_empty(), |this| {
                                this.child(render_commit_list(
                                    "unmerged-commits",
                                    &self.commits,
                                    "",
                                    6,
                                    cx,
                                ))
                            }),
                    )
                    .footer(
                        ModalFooter::new()
                            .start_slot(
                                Button::new("unmerged-restore", "Restore")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.restore(window, cx);
                                    })),
                            )
                            .end_button(
                                Button::new("unmerged-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Primary)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(DismissEvent);
                                    })),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_sha_truncates_long_hashes_and_keeps_short_ones() {
        assert_eq!(
            short_sha("0123456789abcdef0123456789abcdef01234567"),
            "01234567"
        );
        assert_eq!(short_sha("abc"), "abc");
        assert_eq!(short_sha(""), "");
    }

    #[test]
    fn short_sha_does_not_split_a_multibyte_character() {
        let sha = "aaaaaaa\u{e9}tail";
        assert_eq!(short_sha(sha), sha);
    }

    #[test]
    fn tracking_label_is_absent_without_tracking_branches() {
        assert_eq!(tracking_branches_label(&[]), None);
    }

    #[test]
    fn tracking_label_names_the_single_tracking_branch() {
        let branches = [SharedString::from("feature/login")];
        assert_eq!(
            tracking_branches_label(&branches).as_deref(),
            Some("Delete tracking local branch feature/login as well")
        );
    }

    #[test]
    fn one_remote_branch_is_deleted_with_delete_and_several_with_delete_all() {
        let one = [SharedString::from("origin/x")];
        assert_eq!(delete_remote_branches_title(1), "Delete Remote Branch");
        assert_eq!(
            delete_remote_branches_question(&one),
            "Delete remote branch origin/x?"
        );
        assert_eq!(delete_remote_branches_button(1), "Delete");

        let two = [
            SharedString::from("origin/x"),
            SharedString::from("origin/y"),
        ];
        assert_eq!(delete_remote_branches_title(2), "Delete Remote Branches");
        assert_eq!(
            delete_remote_branches_question(&two),
            "Delete remote branches origin/x, origin/y?"
        );
        assert_eq!(delete_remote_branches_button(2), "Delete All");
    }

    #[test]
    fn a_branch_without_unmerged_commits_is_described_as_merged() {
        assert_eq!(
            unmerged_commits_description("x", "main", false),
            vec!["All commits from branch x were merged".to_string()]
        );
        assert_eq!(
            unmerged_commits_description("x", "main", true),
            vec![
                "The branch x was not fully merged to main.".to_string(),
                "Below is the list of unmerged commits.".to_string()
            ]
        );
    }

    #[gpui::test]
    fn enter_closes_the_unmerged_commits_dialog_without_restoring(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let restored = std::rc::Rc::new(std::cell::Cell::new(false));
        let (dialog, cx) = cx.add_window_view(|_, cx| {
            let restored = restored.clone();
            UnmergedCommitsDialog::new(
                "x".into(),
                "main".into(),
                Vec::new(),
                Box::new(move |_, _| restored.set(true)),
                cx,
            )
        });
        dialog.update_in(cx, |dialog, window, cx| {
            dialog.confirm(&Confirm, window, cx)
        });
        assert!(!restored.get(), "Enter restored the deleted branch");
        dialog.update_in(cx, |dialog, window, cx| dialog.restore(window, cx));
        assert!(restored.get());
    }

    struct CommitListProbe(Vec<CommitSummary>);

    impl Render for CommitListProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            v_flex().child(render_commit_list("probe-commits", &self.0, "", 6, cx))
        }
    }

    #[gpui::test]
    fn the_commit_list_is_as_tall_as_its_commit_rows_up_to_the_cap(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        for (count, expected_height) in [(1usize, 36.), (5, 148.), (200, 176.)] {
            let commits = (0..count)
                .map(|index| CommitSummary {
                    sha: SharedString::from(format!("{index:040x}")),
                    subject: SharedString::new_static("subject"),
                    commit_timestamp: 0,
                    author_name: SharedString::new_static("author"),
                    has_parent: true,
                })
                .collect();
            let (_probe, cx) = cx.add_window_view(|_, _| CommitListProbe(commits));
            cx.run_until_parked();
            let bounds = cx
                .debug_bounds("probe-commits")
                .expect("the commit list is painted");
            assert_eq!(
                f32::from(bounds.size.height),
                expected_height,
                "{count} commits"
            );
        }
    }

    #[test]
    fn tracking_label_lists_several_tracking_branches() {
        let branches = [SharedString::from("a"), SharedString::from("b")];
        assert_eq!(
            tracking_branches_label(&branches).as_deref(),
            Some("Delete tracking local branches:")
        );
    }
}
