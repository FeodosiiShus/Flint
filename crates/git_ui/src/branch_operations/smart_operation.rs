use std::path::Path;
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use db::kvp::KeyValueStore;
use file_icons::FileIcons;
use futures::channel::oneshot;
use futures::future::{self, Either};
use git::Oid;
use git::repository::{CommitDetails, GitFailure, GitFailureKind};
use git::stash::StashEntry;
use gpui::{
    Action as _, App, AsyncApp, AsyncWindowContext, Context, DismissEvent, Entity, EventEmitter,
    FocusHandle, Focusable, ListSizingBehavior, SharedString, Task, Window, uniform_list,
};
use menu::{Cancel, Confirm};
use project::git_store::{MissingStash, Repository, RepositoryEvent};
use release_channel::ReleaseChannel;
use time::OffsetDateTime;
use ui::{
    Button, ButtonSize, ButtonStyle, DIALOG_METRICS, DialogWidth, GLASS_RADIUS_MEDIUM, ListItem,
    ListItemSpacing, Modal, ModalFooter, ModalHeader, flat_card_fill, prelude::*,
};
use util::ResultExt as _;
use workspace::ModalView;

use crate::branch_operations::{BranchContext, BranchNotice, NoticeAction, integrate};
use crate::merge_tool::conflict_resolution::{ConflictParams, ResolveMode, ResolverBehavior};

const VIEW_SAVED_CHANGES_LABEL: &str = "View saved changes…";
const LOCAL_CHANGES_NOT_RESTORED_TITLE: &str = "Local changes were not restored";
pub(super) const UPDATE_OPERATION_TITLE: &str = "Update";
const UPDATE_DESTINATION_NAME: &str = "Remote";

const FALLBACK_PRODUCT_NAME: &str = "Flint";
/// Every stash a branch operation makes starts with IntelliJ's
/// `stash.changes.message`, which is how the operation finds it again.
pub(crate) const STASH_MESSAGE: &str = "Uncommitted changes before ";
const REBASE_OPERATION_NAME: &str = "rebase";
const OPERATION_STASH_KEY_PREFIX: &str = "branch-operation-stash";
const INDEX_DOES_NOT_APPLY_MARKER: &str = "try without --index";
const STASH_SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
const NEWEST_STASH_REVISION: &str = "stash@{0}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartOperation {
    Checkout,
    Merge,
    Rebase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartChoice {
    Smart,
    Force,
    Cancel,
}

impl SmartOperation {
    pub fn title_case(self) -> &'static str {
        match self {
            SmartOperation::Checkout => "Checkout",
            SmartOperation::Merge => "Merge",
            SmartOperation::Rebase => "Rebase",
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            SmartOperation::Checkout => "checkout",
            SmartOperation::Merge => "merge",
            SmartOperation::Rebase => "rebase",
        }
    }

    pub fn dialog_title(self) -> String {
        format!("Git {} Problem", self.title_case())
    }

    pub fn smart_label(self) -> String {
        format!("Smart {}", self.title_case())
    }

    pub fn decline_label(self) -> String {
        format!("Don't {}", self.title_case())
    }

    pub fn force_label(self) -> Option<&'static str> {
        match self {
            SmartOperation::Checkout => Some("Force Checkout"),
            SmartOperation::Merge | SmartOperation::Rebase => None,
        }
    }

    pub fn problem_message(self) -> String {
        format!(
            "Your local changes to the following files would be overwritten by {}.",
            self.title_case()
        )
    }

    pub fn explanation(self, product_name: &str) -> String {
        format!(
            "{product_name} can stash the changes, {} and unstash them after that.",
            self.title_case()
        )
    }
}

pub fn confirm_smart_operation(
    context: &BranchContext,
    operation: SmartOperation,
    files: Vec<String>,
    offers_force: bool,
    window: &mut Window,
    cx: &mut App,
) -> Task<SmartChoice> {
    let (sender, receiver) = oneshot::channel();
    let product_name = ReleaseChannel::try_global(cx)
        .map(|channel| channel.display_name())
        .unwrap_or(FALLBACK_PRODUCT_NAME);
    context.open_modal(window, cx, move |_, cx| {
        SmartOperationDialog::new(operation, files, offers_force, product_name, sender, cx)
    });
    cx.background_spawn(async move { receiver.await.unwrap_or(SmartChoice::Cancel) })
}

/// IntelliJ's `GitPreservingProcess` message: "Uncommitted changes before
/// Checkout at 10/20/26, 3:45 PM".
pub fn stash_message_with_date(operation_title: &str, now: OffsetDateTime) -> String {
    let date = now
        .format(STASH_DATE_FORMAT)
        .unwrap_or_else(|_| now.date().to_string());
    format!("{STASH_MESSAGE}{operation_title} at {date}")
}

/// IntelliJ's rebase saves local changes without a date.
pub fn rebase_stash_message() -> String {
    format!("{STASH_MESSAGE}{REBASE_OPERATION_NAME}")
}

pub fn stash_message_now(operation_title: &str) -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    stash_message_with_date(operation_title, now)
}

const STASH_DATE_FORMAT: &[time::format_description::BorrowedFormatItem<'static>] = time::macros::format_description!(
    "[month padding:none]/[day padding:none]/[year repr:last_two], [hour repr:12 padding:none]:[minute] [period]"
);

impl SmartOperation {
    pub fn stash_message(self) -> String {
        match self {
            SmartOperation::Rebase => rebase_stash_message(),
            SmartOperation::Checkout | SmartOperation::Merge => {
                stash_message_now(self.title_case())
            }
        }
    }
}

/// Resolves to the commit of the stash holding the local changes, or `None` if there was nothing
/// to stash.
pub fn stash_local_changes(
    context: &BranchContext,
    message: String,
    cx: &mut App,
) -> Task<Result<Option<Oid>>> {
    let repository = context.repository.clone();
    let has_tracked_changes =
        repository.update(cx, |repository, _| repository.has_tracked_changes());
    let mut older_stashes: Vec<Oid> = repository
        .read(cx)
        .cached_stash()
        .entries
        .iter()
        .map(|entry| entry.oid)
        .collect();
    cx.spawn(async move |cx| {
        if !has_tracked_changes.await?? {
            return anyhow::Ok(None);
        }
        let (newest_before, stash) = repository.update(cx, |repository, cx| {
            let newest_before = repository.show(NEWEST_STASH_REVISION.to_string());
            let stash = repository.stash_all_except_untracked(Some(message.clone()), cx);
            (newest_before, stash)
        });
        let newest_before = shown_stash(newest_before.await.map_err(anyhow::Error::from).flatten());
        older_stashes.extend(newest_before.map(|stash| stash.oid));
        stash.await?;

        // `git stash push` succeeds without stashing anything when git sees no changes, and the
        // cached stash list can lag far behind, so only git's own newest stash tells whether one
        // was made.
        let newest = newest_stash(&repository, cx).await;
        let made = match &newest {
            Some(newest) if older_stashes.contains(&newest.oid) => return anyhow::Ok(None),
            Some(newest) if newest.message.contains(&message) => Some(newest.oid),
            Some(_) | None => {
                let older_stashes = older_stashes.clone();
                wait_for_stash(
                    &repository,
                    move |entry| {
                        entry.message.contains(&message) && !older_stashes.contains(&entry.oid)
                    },
                    cx,
                )
                .await
                .map(|entry| entry.oid)
            }
        };
        if let Some(oid) = made {
            cx.update(|cx| remember_operation_stash(&repository, oid, cx));
        } else {
            anyhow::ensure!(
                newest.is_none() && older_stashes.is_empty(),
                "Could not find the stash with your local changes. Check the stash list."
            );
        }
        anyhow::Ok(made)
    })
}

struct ShownStash {
    oid: Oid,
    message: SharedString,
}

fn shown_stash(shown: Result<CommitDetails>) -> Option<ShownStash> {
    let stash = shown.and_then(|commit| {
        Ok(ShownStash {
            oid: commit.sha.parse()?,
            message: commit.message,
        })
    });
    match stash {
        Ok(stash) => Some(stash),
        Err(error) => {
            log::debug!("no stash to show: {error:#}");
            None
        }
    }
}

async fn newest_stash(repository: &Entity<Repository>, cx: &mut AsyncApp) -> Option<ShownStash> {
    let shown = repository.update(cx, |repository, _| {
        repository.show(NEWEST_STASH_REVISION.to_string())
    });
    shown_stash(shown.await.map_err(anyhow::Error::from).flatten())
}

pub(crate) fn operation_stash_key(repository: &Repository) -> String {
    format!(
        "{OPERATION_STASH_KEY_PREFIX}:{}",
        repository.work_directory_abs_path.display()
    )
}

/// The message is IntelliJ's, so IntelliJ's own leftover stashes look the same; the stash's
/// commit is what tells the one this operation made apart when a later Abort or Continue
/// restores it.
pub(crate) fn remember_operation_stash(
    repository: &Entity<Repository>,
    record: impl ToString,
    cx: &App,
) {
    let key = operation_stash_key(repository.read(cx));
    let record = record.to_string();
    let store = KeyValueStore::global(cx);
    db::write_and_log(
        cx,
        move || async move { store.write_kvp(key, record).await },
    );
}

pub(crate) fn forget_operation_stash(repository: &Entity<Repository>, cx: &App) {
    let key = operation_stash_key(repository.read(cx));
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move { store.delete_kvp(key).await });
}

pub(crate) fn is_operation_stash(repository: &Repository, entry: &StashEntry, cx: &App) -> bool {
    entry.message.contains(STASH_MESSAGE)
        && KeyValueStore::global(cx)
            .read_kvp(&operation_stash_key(repository))
            .log_err()
            .flatten()
            .is_some_and(|record| record.split(' ').next() == Some(&entry.oid.to_string()))
}

#[derive(Clone, Debug)]
pub struct RestoreLabels {
    operation_title: SharedString,
    destination_name: SharedString,
}

impl RestoreLabels {
    pub fn new(
        operation_title: impl Into<SharedString>,
        destination_name: impl Into<SharedString>,
    ) -> Self {
        Self {
            operation_title: operation_title.into(),
            destination_name: destination_name.into(),
        }
    }

    pub fn update() -> Self {
        Self::new(UPDATE_OPERATION_TITLE, UPDATE_DESTINATION_NAME)
    }
}

pub fn restore_local_changes(
    context: &BranchContext,
    stash: Option<Oid>,
    labels: RestoreLabels,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<()>> {
    let Some(oid) = stash else {
        return Task::ready(Ok(()));
    };
    let context = context.clone();
    window.spawn(cx, async move |cx| {
        let pop = cx.update(|_, cx| {
            context.repository.update(cx, |repository, cx| {
                repository.stash_pop_with_index(Some(oid), cx)
            })
        })?;
        let mut popped = pop.await;
        let index_does_not_apply = popped.as_ref().is_err_and(stash_index_does_not_apply);
        if index_does_not_apply {
            let pop = cx.update(|_, cx| {
                context
                    .repository
                    .update(cx, |repository, cx| repository.stash_pop(Some(oid), cx))
            })?;
            popped = pop.await;
        }
        match popped {
            Ok(()) if index_does_not_apply => {
                cx.update(|_, cx| context.notify(staged_changes_not_restored_notice(), cx))
            }
            Ok(()) => Ok(()),
            Err(error) if error.is::<MissingStash>() => cx.update(|_, cx| {
                context.notify(
                    local_changes_not_restored_notice(&labels.operation_title),
                    cx,
                )
            }),
            Err(error) if stash_pop_left_conflicts(&error) => {
                // Git keeps the stash, but its changes are in the working tree now: a later Abort
                // or Continue must not apply them again.
                cx.update(|_, cx| forget_operation_stash(&context.repository, cx))?;
                let resolved = resolve_restore_conflicts(&context, &labels, cx).await?;
                if resolved {
                    let drop = cx.update(|_, cx| {
                        context
                            .repository
                            .update(cx, |repository, cx| repository.stash_drop(Some(oid), cx))
                    })?;
                    drop.await??;
                }
                Ok(())
            }
            Err(error) => Err(error),
        }
    })
}

fn view_saved_changes_action() -> NoticeAction {
    NoticeAction {
        label: SharedString::new_static(VIEW_SAVED_CHANGES_LABEL),
        handler: Rc::new(|window: &mut Window, cx: &mut App| {
            window.dispatch_action(zed_actions::git::ViewStash.boxed_clone(), cx)
        }),
        expires: true,
    }
}

pub(super) fn local_changes_not_restored_notice(operation: &str) -> BranchNotice {
    let mut notice = BranchNotice::warning(format!(
        "Before {operation} your uncommitted changes were saved to stash."
    ))
    .title(LOCAL_CHANGES_NOT_RESTORED_TITLE);
    notice.actions.push(view_saved_changes_action());
    notice
}

pub(super) fn report_failed_restore(
    context: &BranchContext,
    error: &anyhow::Error,
    cx: &mut AsyncWindowContext,
) {
    if let Some(mut notice) = integrate::failure_notice("Could Not Restore Local Changes", error) {
        notice.actions.push(view_saved_changes_action());
        integrate::notify(context, notice, cx);
    }
}

fn staged_changes_not_restored_notice() -> BranchNotice {
    BranchNotice::warning(
        "Your uncommitted changes were restored, but what was staged could not be staged again.",
    )
    .title("Staged changes were not restored")
}

async fn resolve_restore_conflicts(
    context: &BranchContext,
    labels: &RestoreLabels,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    let resolution = cx.update(|window, app| {
        context.resolve_conflicts(
            ConflictParams::for_smart_restore(
                &labels.operation_title,
                &labels.destination_name,
                true,
                vec![context.acting_on_repository(view_saved_changes_action())],
            ),
            ResolverBehavior::Plain,
            ResolveMode::Initial,
            window,
            app,
        )
    })?;
    Ok(resolution.await.all_resolved)
}

fn stash_index_does_not_apply(error: &anyhow::Error) -> bool {
    format!("{error:#}")
        .to_lowercase()
        .contains(INDEX_DOES_NOT_APPLY_MARKER)
}

pub fn stash_pop_left_conflicts(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<GitFailure>()
        .is_some_and(|failure| failure.kind == GitFailureKind::StashConflicts)
}

async fn wait_for_stash(
    repository: &Entity<Repository>,
    matches: impl Fn(&StashEntry) -> bool + 'static,
    cx: &mut AsyncApp,
) -> Option<StashEntry> {
    let find = move |repository: &Repository| {
        let stash = repository.cached_stash();
        stash.entries.iter().find(|entry| matches(entry)).cloned()
    };
    if let Some(entry) = cx.update(|cx| find(repository.read(cx))) {
        return Some(entry);
    }
    let (sender, receiver) = async_channel::unbounded::<StashEntry>();
    let subscription = cx.update(|cx| {
        cx.subscribe(
            repository,
            move |repository, event: &RepositoryEvent, cx| {
                if matches!(event, RepositoryEvent::StashEntriesChanged)
                    && let Some(entry) = find(repository.read(cx))
                {
                    sender.try_send(entry).log_err();
                }
            },
        )
    });
    let received = pin!(receiver.recv());
    let timeout = pin!(cx.background_executor().timer(STASH_SETTLE_TIMEOUT));
    let found = match future::select(received, timeout).await {
        Either::Left((received, _)) => received.log_err(),
        Either::Right(_) => None,
    };
    drop(subscription);
    found
}

struct ListedFile {
    name: SharedString,
    folder: Option<SharedString>,
}

pub(crate) struct SmartOperationDialog {
    operation: SmartOperation,
    files: Vec<ListedFile>,
    offers_force: bool,
    explanation: SharedString,
    sender: Option<oneshot::Sender<SmartChoice>>,
    focus_handle: FocusHandle,
}

impl SmartOperationDialog {
    fn new(
        operation: SmartOperation,
        files: Vec<String>,
        offers_force: bool,
        product_name: &str,
        sender: oneshot::Sender<SmartChoice>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            operation,
            files: files
                .into_iter()
                .map(|file| match file.rsplit_once('/') {
                    Some((folder, name)) => ListedFile {
                        name: SharedString::from(name.to_owned()),
                        folder: Some(SharedString::from(folder.to_owned())),
                    },
                    None => ListedFile {
                        name: SharedString::from(file),
                        folder: None,
                    },
                })
                .collect(),
            offers_force,
            explanation: operation.explanation(product_name).into(),
            sender: Some(sender),
            focus_handle: cx.focus_handle(),
        }
    }

    pub(crate) fn choose(&mut self, choice: SmartChoice, cx: &mut Context<Self>) {
        if let Some(sender) = self.sender.take() {
            sender.send(choice).ok();
        }
        cx.emit(DismissEvent);
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        self.choose(SmartChoice::Cancel, cx);
    }

    fn confirm(&mut self, _: &Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        self.choose(SmartChoice::Smart, cx);
    }
}

impl EventEmitter<DismissEvent> for SmartOperationDialog {}

impl ModalView for SmartOperationDialog {}

impl Focusable for SmartOperationDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn file_icon(name: &str, cx: &App) -> Icon {
    FileIcons::get_icon(Path::new(name), cx)
        .map(Icon::from_path)
        .unwrap_or_else(|| Icon::new(IconName::File))
        .size(IconSize::Medium)
        .color(Color::Muted)
}

impl Render for SmartOperationDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let operation = self.operation;
        let force_label = operation.force_label().filter(|_| self.offers_force);
        let force_warning = force_label.map(|label| {
            Label::new(format!(
                "{label} discards your changes in these files. This can't be undone."
            ))
            .color(Color::Muted)
        });
        let force_button = force_label.map(|label| {
            div()
                .debug_selector(|| "smart-operation-force".into())
                .child(
                    Button::new("smart-operation-force", label)
                        .size(ButtonSize::Medium)
                        .style(ButtonStyle::Danger)
                        .on_click(
                            cx.listener(|this, _, _, cx| this.choose(SmartChoice::Force, cx)),
                        ),
                )
        });

        v_flex()
            .key_context("SmartOperationDialog")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("smart-operation-dialog", None)
                    .header(
                        ModalHeader::new()
                            .headline(operation.dialog_title())
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .gap(px(12.))
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .child(Label::new(operation.problem_message()))
                                    .child(Label::new(self.explanation.clone()).color(Color::Muted))
                                    .children(force_warning),
                            )
                            .child(
                                v_flex()
                                    .w_full()
                                    .max_h(px(204.))
                                    .debug_selector(|| "smart-operation-files".into())
                                    .rounded(GLASS_RADIUS_MEDIUM)
                                    .bg(flat_card_fill(cx))
                                    .overflow_hidden()
                                    .child(
                                        uniform_list(
                                            "smart-operation-files",
                                            self.files.len(),
                                            cx.processor(
                                                |this, range: std::ops::Range<usize>, _window, cx| {
                                                    range
                                                        .filter_map(|index| {
                                                            this.files.get(index).map(|file| {
                                                                ListItem::new((
                                                                    "smart-operation-file",
                                                                    index,
                                                                ))
                                                                .spacing(ListItemSpacing::Dense)
                                                                .selectable(false)
                                                                .horizontal_padding(px(8.), px(8.))
                                                                .start_slot(file_icon(
                                                                    &file.name, cx,
                                                                ))
                                                                .child(
                                                                    h_flex()
                                                                        .w_full()
                                                                        .min_w_0()
                                                                        .gap(px(6.))
                                                                        .child(
                                                                            Label::new(
                                                                                file.name.clone(),
                                                                            )
                                                                            .truncate(),
                                                                        )
                                                                        .when_some(
                                                                            file.folder.clone(),
                                                                            |this, folder| {
                                                                                this.child(
                                                                                    Label::new(folder)
                                                                                        .size(LabelSize::Small)
                                                                                        .color(Color::Placeholder)
                                                                                        .truncate(),
                                                                                )
                                                                            },
                                                                        ),
                                                                )
                                                            })
                                                        })
                                                        .collect::<Vec<_>>()
                                                },
                                            ),
                                        )
                                        .with_sizing_behavior(ListSizingBehavior::Infer)
                                        .w_full()
                                        .max_h(px(204.))
                                        .px(px(4.))
                                        .py(px(4.)),
                                    ),
                            ),
                    )
                    .footer(
                        ModalFooter::new()
                            .when_some(force_button, |this, button| this.start_slot(button))
                            .end_button(
                                div()
                                    .debug_selector(|| "smart-operation-decline".into())
                                    .child(
                                        Button::new(
                                            "smart-operation-decline",
                                            operation.decline_label(),
                                        )
                                        .size(ButtonSize::Medium)
                                        .style(ButtonStyle::Secondary)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.choose(SmartChoice::Cancel, cx)
                                        })),
                                    ),
                            )
                            .end_button(
                                div()
                                    .debug_selector(|| "smart-operation-smart".into())
                                    .child(
                                        Button::new("smart-operation-smart", operation.smart_label())
                                            .size(ButtonSize::Medium)
                                            .style(ButtonStyle::Primary)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.choose(SmartChoice::Smart, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stash_messages_follow_the_intellij_preserving_process() {
        let now = time::macros::datetime!(2026-10-20 15:04 UTC);
        assert_eq!(
            stash_message_with_date("Checkout", now),
            "Uncommitted changes before Checkout at 10/20/26, 3:04 PM"
        );
        assert_eq!(rebase_stash_message(), "Uncommitted changes before rebase");
    }

    #[gpui::test]
    fn enter_in_the_smart_dialog_chooses_the_smart_operation(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (sender, mut receiver) = oneshot::channel();
        let (dialog, cx) = cx.add_window_view(|_, cx| {
            SmartOperationDialog::new(
                SmartOperation::Checkout,
                vec!["a.rs".to_string()],
                true,
                "Flint",
                sender,
                cx,
            )
        });
        dialog.update_in(cx, |dialog, window, cx| {
            dialog.confirm(&Confirm, window, cx)
        });
        assert_eq!(receiver.try_recv().ok().flatten(), Some(SmartChoice::Smart));
    }

    #[gpui::test]
    fn the_files_list_takes_the_height_of_its_rows_up_to_its_cap(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        for (count, expected_height) in [(1usize, 36.), (5, 148.), (200, 204.)] {
            let files = (0..count).map(|index| format!("file{index}.rs")).collect();
            let (sender, _receiver) = oneshot::channel();
            let (_dialog, cx) = cx.add_window_view(move |_, cx| {
                SmartOperationDialog::new(
                    SmartOperation::Checkout,
                    files,
                    false,
                    "Flint",
                    sender,
                    cx,
                )
            });
            cx.run_until_parked();
            let bounds = cx
                .debug_bounds("smart-operation-files")
                .expect("the files list is painted");
            assert_eq!(
                f32::from(bounds.size.height),
                expected_height,
                "{count} files"
            );
        }
    }

    #[test]
    fn local_changes_not_restored_notice_follows_the_bundle_texts() {
        let notice = local_changes_not_restored_notice("merge");
        assert_eq!(
            notice.title.as_deref(),
            Some("Local changes were not restored")
        );
        assert_eq!(
            notice.message.as_ref(),
            "Before merge your uncommitted changes were saved to stash."
        );
        assert_eq!(
            notice.severity,
            crate::branch_operations::NoticeSeverity::Warning
        );
        let labels: Vec<&str> = notice
            .actions
            .iter()
            .map(|action| action.label.as_ref())
            .collect();
        assert_eq!(labels, vec!["View saved changes…"]);
    }

    #[test]
    fn dialog_texts_follow_the_git_problem_wording_for_every_operation() {
        assert_eq!(
            SmartOperation::Checkout.dialog_title(),
            "Git Checkout Problem"
        );
        assert_eq!(SmartOperation::Checkout.smart_label(), "Smart Checkout");
        assert_eq!(SmartOperation::Checkout.decline_label(), "Don't Checkout");
        assert_eq!(SmartOperation::Merge.dialog_title(), "Git Merge Problem");
        assert_eq!(SmartOperation::Merge.smart_label(), "Smart Merge");
        assert_eq!(SmartOperation::Merge.decline_label(), "Don't Merge");
        assert_eq!(SmartOperation::Rebase.dialog_title(), "Git Rebase Problem");
        assert_eq!(SmartOperation::Rebase.smart_label(), "Smart Rebase");
    }

    #[test]
    fn only_checkout_offers_the_force_button() {
        assert_eq!(
            SmartOperation::Checkout.force_label(),
            Some("Force Checkout")
        );
        assert_eq!(SmartOperation::Merge.force_label(), None);
        assert_eq!(SmartOperation::Rebase.force_label(), None);
    }

    #[test]
    fn problem_message_names_the_operation_and_the_explanation_names_the_product() {
        assert_eq!(
            SmartOperation::Checkout.problem_message(),
            "Your local changes to the following files would be overwritten by Checkout."
        );
        assert_eq!(
            SmartOperation::Merge.explanation("Flint"),
            "Flint can stash the changes, Merge and unstash them after that."
        );
    }

    #[test]
    fn only_a_pop_that_left_unmerged_files_counts_as_conflicted() {
        let failure = |kind, message: &str| {
            anyhow::Error::new(GitFailure {
                kind,
                message: message.to_string(),
            })
        };
        let conflicted = failure(GitFailureKind::StashConflicts, "Failed to stash pop:");
        assert!(stash_pop_left_conflicts(&conflicted));
        assert!(stash_pop_left_conflicts(
            &conflicted.context("restoring the local changes")
        ));

        let kept = failure(
            GitFailureKind::Other,
            "Failed to stash pop:\nerror: could not restore untracked files from stash\nThe \
             stash entry is kept in case you need it again.",
        );
        assert!(!stash_pop_left_conflicts(&kept));
        assert!(!stash_pop_left_conflicts(&anyhow::anyhow!(
            "Failed to stash pop:\nCONFLICT (content): Merge conflict in a.rs"
        )));
    }
}
