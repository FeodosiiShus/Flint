#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1103 lines")
)]
use fuzzy::StringMatchCandidate;

use git::Oid;
use git::stash::StashEntry;
use gpui::{
    Action, AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, Modifiers, ModifiersChangedEvent, ParentElement, PromptButton,
    PromptLevel, Render, SharedString, Styled, Subscription, Task, TaskExt, WeakEntity, Window,
    actions,
};
use picker::{Picker, PickerDelegate};
use project::git_store::{Repository, RepositoryEvent};
use std::sync::Arc;
use time::{OffsetDateTime, UtcOffset};
use time_format;
use ui::{Divider, HighlightedLabel, KeyBinding, ListItem, ListItemSpacing, Tooltip, prelude::*};
use ui_input::ErasedEditor;
use util::ResultExt;
use workspace::notifications::DetachAndPromptErr;
use workspace::{ModalView, Workspace};

use crate::branch_operations::smart_operation::stash_pop_left_conflicts;
use crate::branch_operations::{BranchContext, error_notice};
use crate::commit_view::CommitView;
use crate::merge_tool::{self, conflict_resolution::ConflictContext};
use crate::stash_picker;

const UNSTASH_OPERATION: &str = "unstash";

/// Applies or pops a stash like IntelliJ's Unstash: when the stash conflicts with the working
/// tree the Conflicts dialog opens instead of an error, and any other failure is reported with
/// git's own message as "Unstash failed".
pub(crate) fn unstash(
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    oid: Option<Oid>,
    pop: bool,
    window: &mut Window,
    cx: &mut App,
) -> Task<()> {
    let stash = {
        let entries = &repository.read(cx).cached_stash().entries;
        match oid {
            Some(oid) => entries.iter().find(|entry| entry.oid == oid).cloned(),
            None => entries.iter().min_by_key(|entry| entry.index).cloned(),
        }
    };
    let unstash = repository.update(cx, |repository, cx| {
        if pop {
            repository.stash_pop(oid, cx)
        } else {
            repository.stash_apply(oid, cx)
        }
    });
    let window = window.window_handle();
    cx.spawn(async move |cx| match unstash.await {
        Ok(()) => {}
        Err(error) if stash_pop_left_conflicts(&error) => {
            let context = ConflictContext {
                workspace,
                window,
                repository,
            };
            cx.update(|cx| merge_tool::resolve_unstash_conflicts(context, stash, cx));
        }
        Err(error) => {
            if let Some(notice) = error_notice(UNSTASH_OPERATION, &error) {
                let context = BranchContext::new(workspace, repository);
                cx.update(|cx| context.notify(notice, cx));
            }
        }
    })
}

/// IntelliJ's `unstash.drop.confirmation.title` and `unstash.drop.confirmation.message`.
fn drop_confirmation_texts(entry: &StashEntry) -> (String, String) {
    let name = format!("stash@{{{}}}", entry.index);
    (
        format!("Drop {name}?"),
        format!("Do you want to remove {name}?\n\"{}\"", entry.message),
    )
}

actions!(
    stash_picker,
    [
        /// Drop the selected stash entry.
        DropStashItem,
        /// Show the diff view of the selected stash entry.
        ShowStashItem,
    ]
);

pub fn open(
    workspace: &mut Workspace,
    _: &zed_actions::git::ViewStash,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let repository = workspace.project().read(cx).active_repository(cx);
    let weak_workspace = workspace.weak_handle();
    workspace.toggle_modal(window, cx, |window, cx| {
        let width = Rems::from_pixels(px(540.), window);
        StashList::new(repository, weak_workspace, width, window, cx)
    })
}

pub struct StashList {
    width: Rems,
    pub picker: Entity<Picker<StashListDelegate>>,
    picker_focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl StashList {
    fn new(
        repository: Option<Entity<Repository>>,
        workspace: WeakEntity<Workspace>,
        width: Rems,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new_inner(repository, workspace, width, window, cx);
        this._subscriptions
            .push(cx.subscribe(&this.picker, |_, _, _, cx| {
                cx.emit(DismissEvent);
            }));
        this
    }

    fn new_inner(
        repository: Option<Entity<Repository>>,
        workspace: WeakEntity<Workspace>,
        width: Rems,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut _subscriptions = Vec::new();
        let stash_request = repository
            .clone()
            .map(|repository| repository.read_with(cx, |repo, _| repo.cached_stash()));

        if let Some(repo) = repository.clone() {
            _subscriptions.push(
                cx.subscribe_in(&repo, window, |this, _, event, window, cx| {
                    if matches!(event, RepositoryEvent::StashEntriesChanged) {
                        let stash_entries = this.picker.read_with(cx, |picker, cx| {
                            picker
                                .delegate
                                .repo
                                .clone()
                                .map(|repo| repo.read(cx).cached_stash().entries.to_vec())
                        });
                        this.picker.update(cx, |this, cx| {
                            this.delegate.all_stash_entries = stash_entries;
                            this.refresh(window, cx);
                        });
                    }
                }),
            )
        }

        cx.spawn_in(window, async move |this, cx| {
            let stash_entries = stash_request
                .map(|git_stash| git_stash.entries.to_vec())
                .unwrap_or_default();

            this.update_in(cx, |this, window, cx| {
                this.picker.update(cx, |picker, cx| {
                    picker.delegate.all_stash_entries = Some(stash_entries);
                    picker.refresh(window, cx);
                })
            })?;

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);

        let delegate = StashListDelegate::new(repository, workspace, window, cx);
        let picker = cx.new(|cx| {
            Picker::uniform_list(delegate, window, cx)
                .initial_width(width)
                .show_scrollbar(true)
        });
        let picker_focus_handle = picker.focus_handle(cx);
        picker.update(cx, |picker, _| {
            picker.delegate.focus_handle = picker_focus_handle.clone();
        });

        Self {
            picker,
            picker_focus_handle,
            width,
            _subscriptions,
        }
    }

    pub fn handle_drop_stash(
        &mut self,
        _: &DropStashItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            picker
                .delegate
                .drop_stash_at(picker.delegate.selected_index(), window, cx);
        });
        cx.notify();
    }

    pub fn handle_show_stash(
        &mut self,
        _: &ShowStashItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            picker
                .delegate
                .show_stash_at(picker.delegate.selected_index(), window, cx);
        });

        cx.emit(DismissEvent);
    }

    pub fn handle_modifiers_changed(
        &mut self,
        ev: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker
            .update(cx, |picker, _| picker.delegate.modifiers = ev.modifiers)
    }
}

impl ModalView for StashList {}
impl EventEmitter<DismissEvent> for StashList {}
impl Focusable for StashList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.picker_focus_handle.clone()
    }
}

impl Render for StashList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("StashList")
            .w(self.width)
            .on_modifiers_changed(cx.listener(Self::handle_modifiers_changed))
            .on_action(cx.listener(Self::handle_drop_stash))
            .on_action(cx.listener(Self::handle_show_stash))
            .child(self.picker.clone())
    }
}

#[derive(Debug, Clone)]
struct StashEntryMatch {
    entry: StashEntry,
    positions: Vec<usize>,
    formatted_timestamp: String,
    formatted_absolute_timestamp: String,
}

pub struct StashListDelegate {
    matches: Vec<StashEntryMatch>,
    all_stash_entries: Option<Vec<StashEntry>>,
    repo: Option<Entity<Repository>>,
    workspace: WeakEntity<Workspace>,
    selected_index: usize,
    hovered_index: Option<usize>,
    last_query: String,
    modifiers: Modifiers,
    focus_handle: FocusHandle,
    timezone: UtcOffset,
}

impl StashListDelegate {
    fn new(
        repo: Option<Entity<Repository>>,
        workspace: WeakEntity<Workspace>,
        _window: &mut Window,
        cx: &mut Context<StashList>,
    ) -> Self {
        let timezone = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);

        Self {
            matches: vec![],
            repo,
            workspace,
            all_stash_entries: None,
            selected_index: 0,
            hovered_index: None,
            last_query: Default::default(),
            modifiers: Default::default(),
            focus_handle: cx.focus_handle(),
            timezone,
        }
    }

    fn format_message(ix: usize, message: &String) -> String {
        format!("#{}: {}", ix, message)
    }

    fn format_timestamp(timestamp: i64, timezone: UtcOffset) -> String {
        let timestamp =
            OffsetDateTime::from_unix_timestamp(timestamp).unwrap_or(OffsetDateTime::now_utc());
        time_format::format_localized_timestamp(
            timestamp,
            OffsetDateTime::now_utc(),
            timezone,
            time_format::TimestampFormat::Relative,
        )
    }

    fn format_absolute_timestamp(timestamp: i64, timezone: UtcOffset) -> String {
        let timestamp =
            OffsetDateTime::from_unix_timestamp(timestamp).unwrap_or(OffsetDateTime::now_utc());
        time_format::format_localized_timestamp(
            timestamp,
            OffsetDateTime::now_utc(),
            timezone,
            time_format::TimestampFormat::EnhancedAbsolute,
        )
    }

    /// A dropped stash cannot be brought back from Flint, so like IntelliJ's Drop it asks first.
    fn drop_stash_at(&self, ix: usize, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(entry_match) = self.matches.get(ix) else {
            return;
        };
        let oid = entry_match.entry.oid;
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let (title, message) = drop_confirmation_texts(&entry_match.entry);
        let answers = [PromptButton::cancel("Cancel"), PromptButton::new("Drop")];
        let answer = window.prompt(PromptLevel::Warning, &title, Some(&message), &answers, cx);

        cx.spawn(async move |_, cx| {
            if answer.await? != 1 {
                return Ok(());
            }
            repo.update(cx, |repo, cx| repo.stash_drop(Some(oid), cx))
                .await??;
            anyhow::Ok(())
        })
        .detach_and_prompt_err("Failed to drop stash", window, cx, |e, _, _| {
            Some(format!("{e:#}"))
        });
    }

    fn show_stash_at(&self, ix: usize, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(entry_match) = self.matches.get(ix) else {
            return;
        };
        let stash_sha = entry_match.entry.oid.to_string();
        let stash_index = entry_match.entry.index;
        let Some(repo) = self.repo.clone() else {
            return;
        };
        CommitView::open(
            stash_sha,
            repo.downgrade(),
            self.workspace.clone(),
            Some(stash_index),
            None,
            window,
            cx,
        );
    }

    fn unstash(&self, oid: Oid, pop: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        unstash(repo, self.workspace.clone(), Some(oid), pop, window, cx).detach();
        cx.emit(DismissEvent);
    }
}

impl PickerDelegate for StashListDelegate {
    type ListItem = ListItem;

    fn name() -> &'static str {
        "stash picker"
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Select a stash…".into()
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn set_hovered_index(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        self.hovered_index = Some(ix);
        self.set_selected_index(ix, window, cx);
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let Some(all_stash_entries) = self.all_stash_entries.clone() else {
            return Task::ready(());
        };

        let timezone = self.timezone;

        cx.spawn_in(window, async move |picker, cx| {
            let matches: Vec<StashEntryMatch> = if query.is_empty() {
                all_stash_entries
                    .into_iter()
                    .map(|entry| {
                        let formatted_timestamp = Self::format_timestamp(entry.timestamp, timezone);
                        let formatted_absolute_timestamp =
                            Self::format_absolute_timestamp(entry.timestamp, timezone);

                        StashEntryMatch {
                            entry,
                            positions: Vec::new(),
                            formatted_timestamp,
                            formatted_absolute_timestamp,
                        }
                    })
                    .collect()
            } else {
                let candidates = all_stash_entries
                    .iter()
                    .enumerate()
                    .map(|(ix, entry)| {
                        StringMatchCandidate::new(
                            ix,
                            &Self::format_message(entry.index, &entry.message),
                        )
                    })
                    .collect::<Vec<StringMatchCandidate>>();
                fuzzy::match_strings(
                    &candidates,
                    &query,
                    false,
                    true,
                    10000,
                    &Default::default(),
                    cx.background_executor().clone(),
                )
                .await
                .into_iter()
                .map(|candidate| {
                    let entry = all_stash_entries[candidate.candidate_id].clone();
                    let formatted_timestamp = Self::format_timestamp(entry.timestamp, timezone);
                    let formatted_absolute_timestamp =
                        Self::format_absolute_timestamp(entry.timestamp, timezone);

                    StashEntryMatch {
                        entry,
                        positions: candidate.positions,
                        formatted_timestamp,
                        formatted_absolute_timestamp,
                    }
                })
                .collect()
            };

            picker
                .update(cx, |picker, _| {
                    let delegate = &mut picker.delegate;
                    delegate.matches = matches;
                    if delegate.matches.is_empty() {
                        delegate.selected_index = 0;
                    } else {
                        delegate.selected_index =
                            core::cmp::min(delegate.selected_index, delegate.matches.len() - 1);
                    }
                    delegate.last_query = query;
                })
                .log_err();
        })
    }

    fn confirm(&mut self, secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(entry_match) = self.matches.get(self.selected_index()) else {
            return;
        };
        let oid = entry_match.entry.oid;
        self.unstash(oid, secondary, window, cx);
    }

    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        cx.emit(DismissEvent);
    }

    fn render_editor(
        &self,
        editor: &Arc<dyn ErasedEditor>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Div> {
        Some(
            v_flex()
                .w_full()
                .child(
                    h_flex()
                        .h(px(40.))
                        .pl(px(14.))
                        .pr(px(10.))
                        .gap(px(8.))
                        .flex_none()
                        .overflow_hidden()
                        .child(
                            Icon::new(IconName::MagnifyingGlass)
                                .size(IconSize::Medium)
                                .color(Color::Muted),
                        )
                        .child(div().flex_1().min_w_0().child(editor.render(window, cx))),
                )
                .child(Divider::horizontal()),
        )
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let entry_match = &self.matches[ix];

        let stash_message =
            Self::format_message(entry_match.entry.index, &entry_match.entry.message);
        let positions = entry_match.positions.clone();
        let stash_label = HighlightedLabel::new(stash_message, positions)
            .truncate()
            .into_any_element();

        let branch_name = entry_match.entry.branch.clone().unwrap_or_default();
        let branch_info = h_flex()
            .gap(px(6.))
            .w_full()
            .child(
                Label::new(branch_name)
                    .truncate()
                    .color(Color::Muted)
                    .size(LabelSize::Small),
            )
            .child(Label::new("·").color(Color::Muted).size(LabelSize::Small))
            .child(
                Label::new(entry_match.formatted_timestamp.clone())
                    .color(Color::Muted)
                    .size(LabelSize::Small),
            );

        let view_button = {
            let focus_handle = self.focus_handle.clone();
            div()
                .debug_selector(move || format!("stash-view-row-{ix}"))
                .flex_none()
                .child(
                    IconButton::new(("view-stash", ix), IconName::Eye)
                        .icon_size(IconSize::Small)
                        .tooltip(move |_, cx| {
                            Tooltip::for_action_in("View Stash", &ShowStashItem, &focus_handle, cx)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.delegate.show_stash_at(ix, window, cx);
                            cx.emit(DismissEvent);
                        })),
                )
        };

        let pop_button = {
            let focus_handle = self.focus_handle.clone();
            IconButton::new(("pop-stash", ix), IconName::MaximizeAlt)
                .icon_size(IconSize::Small)
                .tooltip(move |_, cx| {
                    Tooltip::for_action_in("Pop Stash", &menu::SecondaryConfirm, &focus_handle, cx)
                })
                .on_click(|_, window, cx| {
                    window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx);
                })
        };

        let drop_button = {
            let focus_handle = self.focus_handle.clone();
            IconButton::new(("drop-stash", ix), IconName::Trash)
                .icon_size(IconSize::Small)
                .tooltip(move |_, cx| {
                    Tooltip::for_action_in("Drop Stash", &DropStashItem, &focus_handle, cx)
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.delegate.drop_stash_at(ix, window, cx);
                }))
        };

        let show_actions = selected || self.hovered_index == Some(ix);
        let mut item = ListItem::new(format!("stash-{ix}"))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(selected)
            .start_slot(
                Icon::new(IconName::BoxOpen)
                    .size(IconSize::Medium)
                    .color(Color::Muted),
            )
            .child(
                v_flex()
                    .id(format!("stash-tooltip-{ix}"))
                    .debug_selector(move || format!("stash-row-{ix}"))
                    .min_w_0()
                    .flex_1()
                    .child(stash_label)
                    .child(branch_info)
                    .tooltip({
                        let stash_message = Self::format_message(
                            entry_match.entry.index,
                            &entry_match.entry.message,
                        );
                        let absolute_timestamp = entry_match.formatted_absolute_timestamp.clone();

                        Tooltip::element(move |_, _| {
                            v_flex()
                                .child(Label::new(stash_message.clone()))
                                .child(
                                    Label::new(absolute_timestamp.clone())
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                                .into_any_element()
                        })
                    }),
            );
        if show_actions {
            item = item.end_slot(
                h_flex()
                    .gap(px(2.))
                    .child(view_button)
                    .child(pop_button)
                    .child(drop_button),
            );
        }
        Some(item)
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        Some("No stashes found".into())
    }

    fn render_footer(&self, _: &mut Window, cx: &mut Context<Picker<Self>>) -> Option<AnyElement> {
        if self.matches.is_empty() {
            return None;
        }

        let focus_handle = self.focus_handle.clone();

        Some(
            v_flex()
                .w_full()
                .child(Divider::horizontal())
                .child(
                    h_flex()
                        .w_full()
                        .h(px(36.))
                        .px(px(8.))
                        .gap(px(2.))
                        .justify_end()
                        .items_center()
                        .child(
                            Button::new("drop-stash", "Drop")
                                .style(ButtonStyle::Ghost)
                                .key_binding(KeyBinding::for_action_in(
                                    &stash_picker::DropStashItem,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(
                                        stash_picker::DropStashItem.boxed_clone(),
                                        cx,
                                    )
                                }),
                        )
                        .child(
                            div()
                                .debug_selector(|| "stash-view-footer".into())
                                .flex_none()
                                .child(
                                    Button::new("view-stash", "View")
                                        .style(ButtonStyle::Ghost)
                                        .key_binding(KeyBinding::for_action_in(
                                            &stash_picker::ShowStashItem,
                                            &focus_handle,
                                            cx,
                                        ))
                                        .on_click(cx.listener(move |picker, _, window, cx| {
                                            cx.stop_propagation();
                                            let selected_ix = picker.delegate.selected_index();
                                            picker.delegate.show_stash_at(selected_ix, window, cx);
                                            cx.emit(DismissEvent);
                                        })),
                                ),
                        )
                        .child(
                            Button::new("pop-stash", "Pop")
                                .style(ButtonStyle::Ghost)
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::SecondaryConfirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::SecondaryConfirm.boxed_clone(), cx)
                                }),
                        )
                        .child(
                            Button::new("apply-stash", "Apply")
                                .style(ButtonStyle::Ghost)
                                .key_binding(KeyBinding::for_action_in(
                                    &menu::Confirm,
                                    &focus_handle,
                                    cx,
                                ))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(menu::Confirm.boxed_clone(), cx)
                                }),
                        ),
                )
                .into_any(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use git::{Oid, stash::StashEntry};
    use gpui::{TestAppContext, VisualTestContext};
    use picker::PickerDelegate;
    use project::{FakeFs, Project};
    use settings::SettingsStore;
    use workspace::MultiWorkspace;

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);

            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        })
    }

    /// Convenience function for creating `StashEntry` instances during tests.
    /// Feel free to update in case you need to provide extra fields.
    fn stash_entry(index: usize, message: &str, branch: Option<&str>) -> StashEntry {
        let oid = Oid::from_str(&format!("{:0>40x}", index)).unwrap();

        StashEntry {
            index,
            oid,
            message: message.to_string(),
            branch: branch.map(Into::into),
            timestamp: 1000 - index as i64,
        }
    }

    #[gpui::test]
    async fn test_show_stash_dismisses(cx: &mut TestAppContext) {
        init_test(cx);

        let fs = FakeFs::new(cx.executor());
        let project = Project::test(fs, [], cx).await;
        let multi_workspace =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let cx = &mut VisualTestContext::from_window(*multi_workspace, cx);
        let workspace = multi_workspace
            .update(cx, |workspace, _, _| workspace.workspace().clone())
            .unwrap();
        let stash_entries = vec![
            stash_entry(0, "stash #0", Some("main")),
            stash_entry(1, "stash #1", Some("develop")),
        ];

        let stash_list = workspace.update_in(cx, |workspace, window, cx| {
            let weak_workspace = workspace.weak_handle();

            workspace.toggle_modal(window, cx, move |window, cx| {
                let width = Rems::from_pixels(px(540.), window);
                StashList::new(None, weak_workspace, width, window, cx)
            });

            assert!(workspace.active_modal::<StashList>(cx).is_some());
            workspace.active_modal::<StashList>(cx).unwrap()
        });

        cx.run_until_parked();
        stash_list.update(cx, |stash_list, cx| {
            stash_list.picker.update(cx, |picker, _| {
                picker.delegate.all_stash_entries = Some(stash_entries);
            });
        });

        stash_list
            .update_in(cx, |stash_list, window, cx| {
                stash_list.picker.update(cx, |picker, cx| {
                    picker.delegate.update_matches(String::new(), window, cx)
                })
            })
            .await;

        cx.run_until_parked();
        stash_list.update_in(cx, |stash_list, window, cx| {
            assert_eq!(stash_list.picker.read(cx).delegate.matches.len(), 2);
            stash_list.handle_show_stash(&Default::default(), window, cx);
        });

        workspace.update(cx, |workspace, cx| {
            assert!(workspace.active_modal::<StashList>(cx).is_none());
        });
    }

    #[gpui::test]
    async fn test_view_stash_row_button_dismisses(cx: &mut TestAppContext) {
        let mut fixture = open_stash_list(cx, vec![stash_entry(0, "stash #0", Some("main"))]).await;
        fixture.cx.update(|window, _| window.refresh());
        fixture.cx.run_until_parked();
        let row = fixture
            .cx
            .debug_bounds("stash-row-0")
            .expect("the stash row is rendered");
        fixture
            .cx
            .simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        fixture.cx.update(|window, _| window.refresh());
        fixture.cx.run_until_parked();
        let row_button = fixture
            .cx
            .debug_bounds("stash-view-row-0")
            .expect("the row view button is rendered on hover");
        fixture
            .cx
            .simulate_click(row_button.center(), gpui::Modifiers::none());
        fixture.cx.run_until_parked();

        fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
            assert!(
                workspace.active_modal::<StashList>(cx).is_none(),
                "View on a stash row closes the stash picker"
            );
        });
    }

    #[gpui::test]
    async fn test_view_stash_footer_button_dismisses(cx: &mut TestAppContext) {
        let mut fixture = open_stash_list(cx, vec![stash_entry(0, "stash #0", Some("main"))]).await;
        fixture.cx.update(|window, _| window.refresh());
        fixture.cx.run_until_parked();
        let view_button = fixture
            .cx
            .debug_bounds("stash-view-footer")
            .expect("the footer View button is rendered");
        fixture
            .cx
            .simulate_click(view_button.center(), gpui::Modifiers::none());
        fixture.cx.run_until_parked();

        fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
            assert!(
                workspace.active_modal::<StashList>(cx).is_none(),
                "the footer View button closes the stash picker"
            );
        });
    }

    #[test]
    fn drop_confirmation_names_the_stash_like_intellij() {
        let (title, message) =
            drop_confirmation_texts(&stash_entry(2, "WIP on main: fix", Some("main")));
        assert_eq!(title, "Drop stash@{2}?");
        assert_eq!(
            message,
            "Do you want to remove stash@{2}?\n\"WIP on main: fix\""
        );
    }

    struct StashFixture {
        fs: std::sync::Arc<FakeFs>,
        workspace: Entity<Workspace>,
        stash_list: Entity<StashList>,
        cx: VisualTestContext,
    }

    const DOT_GIT: &str = util::path!("/project/.git");

    async fn open_stash_list(cx: &mut TestAppContext, entries: Vec<StashEntry>) -> StashFixture {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            util::path!("/project"),
            serde_json::json!({ ".git": {}, "file.txt": "content" }),
        )
        .await;
        fs.with_git_state(std::path::Path::new(DOT_GIT), true, |state| {
            state.stash_entries = git::stash::GitStash {
                entries: entries.into(),
            };
        })
        .expect("the fake repository exists");
        let project = Project::test(
            fs.clone(),
            [std::path::Path::new(util::path!("/project"))],
            cx,
        )
        .await;
        cx.run_until_parked();
        let multi_workspace =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let mut cx = VisualTestContext::from_window(*multi_workspace, cx);
        let workspace = multi_workspace
            .update(&mut cx, |workspace, _, _| workspace.workspace().clone())
            .expect("the window is open");
        workspace.update_in(&mut cx, |workspace, window, cx| {
            open(workspace, &zed_actions::git::ViewStash, window, cx)
        });
        cx.run_until_parked();
        let stash_list = workspace.read_with(&cx, |workspace, cx| {
            workspace
                .active_modal::<StashList>(cx)
                .expect("git: view stash opens the stash list")
        });
        StashFixture {
            fs,
            workspace,
            stash_list,
            cx,
        }
    }

    impl StashFixture {
        fn fake_stashes(&self) -> Vec<String> {
            self.fs
                .with_git_state(std::path::Path::new(DOT_GIT), false, |state| {
                    state
                        .stash_entries
                        .entries
                        .iter()
                        .map(|entry| entry.message.clone())
                        .collect()
                })
                .expect("the fake repository exists")
        }

        fn select(&mut self, index: usize) {
            self.stash_list
                .update_in(&mut self.cx, |stash_list, window, cx| {
                    stash_list.picker.update(cx, |picker, cx| {
                        picker.set_selected_index(index, None, false, window, cx)
                    })
                });
        }

        fn notices(&mut self) -> Vec<(Option<String>, String)> {
            self.workspace.read_with(&self.cx, |workspace, cx| {
                workspace
                    .notification_views()
                    .into_iter()
                    .filter_map(|view| {
                        view.downcast::<crate::branch_operations::branch_notification::BranchNotification>()
                            .ok()
                    })
                    .map(|notification| {
                        let notice = notification.read(cx).notice();
                        (
                            notice.title.as_ref().map(|title| title.to_string()),
                            notice.message.to_string(),
                        )
                    })
                    .collect()
            })
        }
    }

    #[gpui::test]
    async fn test_pop_from_the_list_pops_the_selected_stash(cx: &mut TestAppContext) {
        let mut fixture = open_stash_list(
            cx,
            vec![
                stash_entry(0, "stash #0", Some("main")),
                stash_entry(1, "stash #1", Some("develop")),
            ],
        )
        .await;
        fixture.select(1);
        fixture
            .stash_list
            .update_in(&mut fixture.cx, |stash_list, window, cx| {
                stash_list
                    .picker
                    .update(cx, |picker, cx| picker.delegate.confirm(true, window, cx))
            });
        fixture.cx.run_until_parked();

        assert_eq!(fixture.fake_stashes(), vec!["stash #0".to_string()]);
        assert!(fixture.notices().is_empty());
        fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
            assert!(workspace.active_modal::<StashList>(cx).is_none());
        });
    }

    #[gpui::test]
    async fn test_failed_pop_from_the_list_reports_unstash_failed(cx: &mut TestAppContext) {
        let mut fixture = open_stash_list(cx, vec![stash_entry(0, "stash #0", Some("main"))]).await;
        fixture
            .fs
            .with_git_state(std::path::Path::new(DOT_GIT), false, |state| {
                state.stash_entries = git::stash::GitStash::default();
            })
            .expect("the fake repository exists");
        fixture
            .stash_list
            .update_in(&mut fixture.cx, |stash_list, window, cx| {
                stash_list
                    .picker
                    .update(cx, |picker, cx| picker.delegate.confirm(true, window, cx))
            });
        fixture.cx.run_until_parked();

        assert!(!fixture.cx.has_pending_prompt());
        assert_eq!(
            fixture.notices(),
            vec![(
                Some("Unstash failed".to_string()),
                "This stash no longer exists. It may have been popped or dropped.".to_string()
            )]
        );
    }

    #[gpui::test]
    async fn test_drop_removes_the_shown_stash_when_the_list_changed_during_the_prompt(
        cx: &mut TestAppContext,
    ) {
        let mut fixture = open_stash_list(cx, vec![stash_entry(0, "stash #0", Some("main"))]).await;
        fixture
            .stash_list
            .update_in(&mut fixture.cx, |stash_list, window, cx| {
                stash_list.handle_drop_stash(&DropStashItem, window, cx)
            });
        fixture.cx.run_until_parked();

        fixture
            .fs
            .with_git_state(std::path::Path::new(DOT_GIT), true, |state| {
                state.stash_entries = git::stash::GitStash {
                    entries: vec![
                        StashEntry {
                            index: 0,
                            ..stash_entry(7, "pushed meanwhile", Some("main"))
                        },
                        StashEntry {
                            index: 1,
                            ..stash_entry(0, "stash #0", Some("main"))
                        },
                    ]
                    .into(),
                };
            })
            .expect("the fake repository exists");
        fixture.cx.run_until_parked();
        fixture.cx.simulate_prompt_answer("Drop");
        fixture.cx.run_until_parked();

        assert_eq!(fixture.fake_stashes(), vec!["pushed meanwhile".to_string()]);
        assert!(!fixture.cx.has_pending_prompt());
    }

    #[gpui::test]
    async fn test_drop_asks_before_removing_the_stash(cx: &mut TestAppContext) {
        let mut fixture = open_stash_list(
            cx,
            vec![
                stash_entry(0, "stash #0", Some("main")),
                stash_entry(1, "stash #1", Some("develop")),
            ],
        )
        .await;
        fixture.select(1);
        fixture
            .stash_list
            .update_in(&mut fixture.cx, |stash_list, window, cx| {
                stash_list.handle_drop_stash(&DropStashItem, window, cx)
            });
        fixture.cx.run_until_parked();

        assert_eq!(
            fixture.cx.pending_prompt(),
            Some((
                "Drop stash@{1}?".to_string(),
                "Do you want to remove stash@{1}?\n\"stash #1\"".to_string()
            ))
        );
        fixture.cx.simulate_prompt_answer("Cancel");
        fixture.cx.run_until_parked();

        assert_eq!(
            fixture.fake_stashes(),
            vec!["stash #0".to_string(), "stash #1".to_string()]
        );
    }
}
