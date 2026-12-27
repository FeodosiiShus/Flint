use fuzzy::StringMatchCandidate;
use git::Oid;
use git::stash::StashEntry;
use gpui::{
    Action, AnyElement, App, Context, DismissEvent, Entity, FocusHandle, InteractiveElement,
    IntoElement, Modifiers, ParentElement, PromptButton, PromptLevel, SharedString, Styled, Task,
    WeakEntity, Window,
};
use picker::{Picker, PickerDelegate};
use project::git_store::Repository;
use std::sync::Arc;
use time::{OffsetDateTime, UtcOffset};
use time_format;
use ui::{Divider, HighlightedLabel, KeyBinding, ListItem, ListItemSpacing, Tooltip, prelude::*};
use ui_input::ErasedEditor;
use util::ResultExt;
use workspace::Workspace;
use workspace::notifications::DetachAndPromptErr;

use super::{DropStashItem, ShowStashItem, StashList, drop_confirmation_texts, unstash};
use crate::commit_view::CommitView;
use crate::stash_picker;

#[derive(Debug, Clone)]
pub(super) struct StashEntryMatch {
    entry: StashEntry,
    positions: Vec<usize>,
    formatted_timestamp: String,
    formatted_absolute_timestamp: String,
}

pub struct StashListDelegate {
    pub(super) matches: Vec<StashEntryMatch>,
    pub(super) all_stash_entries: Option<Vec<StashEntry>>,
    pub(super) repo: Option<Entity<Repository>>,
    workspace: WeakEntity<Workspace>,
    selected_index: usize,
    hovered_index: Option<usize>,
    last_query: String,
    pub(super) modifiers: Modifiers,
    pub(super) focus_handle: FocusHandle,
    timezone: UtcOffset,
}

impl StashListDelegate {
    pub(super) fn new(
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
    pub(super) fn drop_stash_at(
        &self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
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

    pub(super) fn show_stash_at(
        &self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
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
