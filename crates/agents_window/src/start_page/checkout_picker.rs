use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

use fs::Fs;
use fuzzy::{StringMatch, StringMatchCandidate};
use git_ui_core::worktree_dialog::{
    PathStatus, check_worktree_path, default_location, remembered_choices,
};
use gpui::{
    App, Context, DismissEvent, Div, Entity, Role, SharedString, Task, WeakEntity, Window, px,
};
use picker::{ErasedEditor, Picker, PickerDelegate, RelativeHeight, RelativeWidth};
use ui::{Button, ButtonStyle, Divider, HighlightedLabel, ListItem, Tooltip, separator_color};
use util::ResultExt as _;

use super::checkout_rows::{CheckoutAction, CheckoutRow, CheckoutSnapshot, checkout_rows};
use super::*;

const MAX_MATCHES: usize = 1000;
const RECENT_BRANCHES: usize = 5;

#[derive(Clone)]
enum CheckoutEntry {
    Local,
    NewWorktree,
    Row { row: usize, positions: Vec<usize> },
    NoMatches,
}

pub(crate) struct CheckoutPickerDelegate {
    rows: Vec<CheckoutRow>,
    branch_rows: usize,
    candidates: Arc<[StringMatchCandidate]>,
    entries: Vec<CheckoutEntry>,
    selected_index: usize,
    current: CheckoutAction,
    local_detail: Option<SharedString>,
    restore_action: Option<CheckoutAction>,
    preserve_selection: bool,
    on_pick: Rc<dyn Fn(CheckoutAction, &mut Window, &mut App)>,
    problem: Option<SharedString>,
    on_retry: Option<Rc<dyn Fn(&mut App)>>,
}

struct CheckoutPickerData {
    rows: Vec<CheckoutRow>,
    branch_rows: usize,
    current: CheckoutAction,
    local_detail: Option<SharedString>,
    problem: Option<SharedString>,
    on_retry: Option<Rc<dyn Fn(&mut App)>>,
}

fn candidates_of(rows: &[CheckoutRow]) -> Arc<[StringMatchCandidate]> {
    rows.iter()
        .enumerate()
        .map(|(index, row)| StringMatchCandidate::new(index, &row.search_text))
        .collect()
}

impl CheckoutPickerDelegate {
    fn new(
        rows: Vec<CheckoutRow>,
        branch_rows: usize,
        current: CheckoutAction,
        local_detail: Option<SharedString>,
        on_pick: Rc<dyn Fn(CheckoutAction, &mut Window, &mut App)>,
        problem: Option<SharedString>,
        on_retry: Option<Rc<dyn Fn(&mut App)>>,
    ) -> Self {
        let candidates = candidates_of(&rows);
        let mut delegate = Self {
            rows,
            branch_rows,
            candidates,
            entries: Vec::new(),
            selected_index: 0,
            current,
            local_detail,
            restore_action: None,
            preserve_selection: false,
            on_pick,
            problem,
            on_retry,
        };
        delegate.entries = delegate.default_entries();
        delegate.selected_index = delegate.current_entry();
        delegate
    }

    fn default_entries(&self) -> Vec<CheckoutEntry> {
        let mut entries = vec![CheckoutEntry::Local, CheckoutEntry::NewWorktree];
        let recent = self.branch_rows.min(RECENT_BRANCHES);
        entries.extend((0..recent).map(|row| CheckoutEntry::Row {
            row,
            positions: Vec::new(),
        }));
        if let Some(current_row) = self.rows.iter().position(|row| row.action == self.current)
            && current_row >= recent
        {
            entries.push(CheckoutEntry::Row {
                row: current_row,
                positions: Vec::new(),
            });
        }
        entries
    }

    fn action_at(&self, index: usize) -> Option<CheckoutAction> {
        match self.entries.get(index)? {
            CheckoutEntry::Local => Some(CheckoutAction::Local),
            CheckoutEntry::NewWorktree => Some(CheckoutAction::NewWorktree),
            CheckoutEntry::Row { row, .. } => self.rows.get(*row).map(|row| row.action.clone()),
            CheckoutEntry::NoMatches => None,
        }
    }

    fn entry_for_action(&self, action: &CheckoutAction) -> Option<usize> {
        self.entries.iter().position(|entry| match entry {
            CheckoutEntry::Local => *action == CheckoutAction::Local,
            CheckoutEntry::NewWorktree => *action == CheckoutAction::NewWorktree,
            CheckoutEntry::Row { row, .. } => {
                self.rows.get(*row).is_some_and(|row| &row.action == action)
            }
            CheckoutEntry::NoMatches => false,
        })
    }

    fn is_current(&self, action: &CheckoutAction) -> bool {
        action == &self.current
    }

    fn current_entry(&self) -> usize {
        self.entries
            .iter()
            .position(|entry| match entry {
                CheckoutEntry::Local => self.is_current(&CheckoutAction::Local),
                CheckoutEntry::NewWorktree => self.is_current(&CheckoutAction::NewWorktree),
                CheckoutEntry::Row { row, .. } => self
                    .rows
                    .get(*row)
                    .is_some_and(|row| self.is_current(&row.action)),
                CheckoutEntry::NoMatches => false,
            })
            .unwrap_or(0)
    }

    fn replace_with(&mut self, data: CheckoutPickerData) -> bool {
        if self.rows == data.rows
            && self.problem == data.problem
            && self.local_detail == data.local_detail
            && self.current == data.current
        {
            return false;
        }
        self.restore_action = self.action_at(self.selected_index);
        self.candidates = candidates_of(&data.rows);
        self.rows = data.rows;
        self.branch_rows = data.branch_rows;
        self.current = data.current;
        self.local_detail = data.local_detail;
        self.problem = data.problem;
        self.on_retry = data.on_retry;
        self.preserve_selection = true;
        true
    }

    fn fixed_choice(&self, index: usize, cx: &mut Context<Picker<Self>>) -> ListItem {
        let (name, detail, selector) = if index == 0 {
            (
                SharedString::new_static("Work in the folder"),
                self.local_detail.clone(),
                "checkout-local",
            )
        } else {
            (
                SharedString::new_static("New worktree"),
                None,
                "checkout-new-worktree",
            )
        };
        let action = if index == 0 {
            CheckoutAction::Local
        } else {
            CheckoutAction::NewWorktree
        };
        let is_current = self.is_current(&action);
        ListItem::new(index)
            .inset(true)
            .aria_role(Role::MenuItemCheckBox)
            .aria_label(name.clone())
            .aria_checked(is_current)
            .toggle_state(self.selected_index == index)
            .start_slot(
                div()
                    .child(
                        Icon::new(IconName::Check)
                            .size(IconSize::Medium)
                            .color(Color::Accent),
                    )
                    .when(!is_current, |slot| slot.invisible()),
            )
            .on_click(cx.listener(move |picker, _, window, cx| {
                picker.delegate.selected_index = index;
                picker.delegate.confirm(false, window, cx);
            }))
            .on_hover(cx.listener(move |picker, hovered, _, cx| {
                if *hovered {
                    picker.delegate.selected_index = index;
                    cx.notify();
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .debug_selector(move || selector.to_string())
                    .child(HighlightedLabel::new(name, Vec::new()))
                    .when_some(detail, |this, detail| {
                        this.child(
                            Label::new(detail)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        )
                    }),
            )
    }
}

impl PickerDelegate for CheckoutPickerDelegate {
    type ListItem = AnyElement;

    fn name() -> &'static str {
        "agent checkout picker"
    }

    fn match_count(&self) -> usize {
        self.entries.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = index.min(self.entries.len().saturating_sub(1));
        cx.notify();
    }

    fn can_select(
        &self,
        index: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> bool {
        matches!(
            self.entries.get(index),
            Some(CheckoutEntry::Local | CheckoutEntry::NewWorktree | CheckoutEntry::Row { .. })
        )
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Search branches and worktrees…".into()
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        Some(SharedString::new_static("No branches or worktrees match"))
    }

    fn render_editor(
        &self,
        editor: &Arc<dyn ErasedEditor>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Div> {
        Some(
            v_flex()
                .child(self.fixed_choice(0, cx))
                .child(self.fixed_choice(1, cx))
                .child(
                    h_flex()
                        .h(px(40.))
                        .pl(px(14.))
                        .pr(px(10.))
                        .gap(px(8.))
                        .flex_none()
                        .items_center()
                        .overflow_hidden()
                        .debug_selector(|| "checkout-search".into())
                        .child(
                            Icon::new(IconName::MagnifyingGlass)
                                .size(IconSize::Medium)
                                .color(Color::Placeholder),
                        )
                        .child(div().flex_1().min_w_0().child(editor.render(window, cx))),
                )
                .child(Divider::horizontal()),
        )
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let preserve = self.preserve_selection;
        self.preserve_selection = false;
        let restore = if preserve {
            self.restore_action.take()
        } else {
            None
        };
        if query.trim().is_empty() {
            self.entries = self.default_entries();
            let restored = restore
                .as_ref()
                .and_then(|action| self.entry_for_action(action));
            self.selected_index = restored.unwrap_or_else(|| self.current_entry());
            cx.notify();
            return Task::ready(());
        }
        let candidates = self.candidates.clone();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |picker, cx| {
            let cancel = AtomicBool::new(false);
            let query = query.trim().to_owned();
            let matches = fuzzy::match_strings(
                &candidates,
                &query,
                false,
                true,
                MAX_MATCHES,
                &cancel,
                executor,
            )
            .await;
            picker
                .update(cx, |picker, cx| {
                    let delegate = &mut picker.delegate;
                    delegate.entries = matched_entries(delegate, matches, &query);
                    delegate.selected_index = match &restore {
                        Some(action) => delegate.entry_for_action(action).unwrap_or(2),
                        None => 2,
                    };
                    cx.notify();
                })
                .ok();
        })
    }

    fn confirm(&mut self, _secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(action) = self.action_at(self.selected_index) else {
            return;
        };
        let on_pick = self.on_pick.clone();
        on_pick(action, window, cx);
        self.dismissed(window, cx);
    }

    fn dismissed(&mut self, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        cx.emit(DismissEvent);
    }

    fn render_footer(
        &self,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let text = self.problem.clone()?;
        let on_retry = self.on_retry.clone();
        Some(
            h_flex()
                .w_full()
                .h(px(40.))
                .px(px(14.))
                .gap(px(8.))
                .border_t_1()
                .border_color(separator_color(cx))
                .child(
                    div()
                        .id("checkout-picker-problem")
                        .debug_selector(|| "checkout-picker-problem".into())
                        .flex_1()
                        .min_w_0()
                        .tooltip(Tooltip::text(text.clone()))
                        .child(
                            Label::new(text)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                )
                .when_some(on_retry, |this, on_retry| {
                    this.child(
                        div()
                            .debug_selector(|| "checkout-picker-retry".into())
                            .child(
                                Button::new("checkout-picker-retry", "Retry")
                                    .style(ButtonStyle::Secondary)
                                    .on_click(move |_, _, cx| on_retry(cx)),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        match self.entries.get(index)? {
            CheckoutEntry::Local | CheckoutEntry::NewWorktree => {
                Some(div().h(px(0.)).into_any_element())
            }
            CheckoutEntry::NoMatches => Some(
                ListItem::new(index)
                    .inset(true)
                    .selectable(false)
                    .toggle_state(false)
                    .child(
                        div().debug_selector(|| "checkout-no-matches".into()).child(
                            Label::new("No branches or worktrees match")
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ),
                    )
                    .into_any_element(),
            ),
            CheckoutEntry::Row { row, positions } => {
                let row = self.rows.get(*row)?;
                let is_current = self.is_current(&row.action);
                let selector = row.selector.clone();
                let aria_label: SharedString = match &row.detail {
                    Some(detail) => format!("{}, {}", row.name, detail).into(),
                    None => row.name.clone(),
                };
                Some(
                    ListItem::new(index)
                        .inset(true)
                        .aria_role(Role::MenuItemCheckBox)
                        .aria_label(aria_label)
                        .aria_checked(is_current)
                        .toggle_state(selected)
                        .start_slot(
                            div()
                                .child(
                                    Icon::new(IconName::Check)
                                        .size(IconSize::Medium)
                                        .color(Color::Accent),
                                )
                                .when(!is_current, |slot| slot.invisible()),
                        )
                        .on_click(cx.listener(move |picker, _, window, cx| {
                            picker.delegate.selected_index = index;
                            picker.delegate.confirm(false, window, cx);
                            cx.stop_propagation();
                        }))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap(px(8.))
                                .debug_selector(move || selector)
                                .child(HighlightedLabel::new(row.name.clone(), positions.clone()))
                                .when_some(row.detail.clone(), |this, detail| {
                                    this.child(
                                        Label::new(detail)
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate(),
                                    )
                                }),
                        )
                        .into_any_element(),
                )
            }
        }
    }
}

fn matched_entries(
    delegate: &CheckoutPickerDelegate,
    mut matches: Vec<StringMatch>,
    query: &str,
) -> Vec<CheckoutEntry> {
    let mut entries = vec![CheckoutEntry::Local, CheckoutEntry::NewWorktree];
    if matches.is_empty() {
        entries.push(CheckoutEntry::NoMatches);
        return entries;
    }
    // The fuzzy score penalises a branch whose search text carries its worktree path, so an
    // exact branch name can lose to a longer name that only contains the letters. Put exact
    // names first, then names starting with the search, keeping the fuzzy order within each.
    matches.sort_by_key(|found| {
        let name = delegate
            .rows
            .get(found.candidate_id)
            .map(|row| row.name.as_ref())
            .unwrap_or("");
        exact_rank(name, query)
    });
    entries.extend(matches.into_iter().filter_map(|found| {
        let row = delegate.rows.get(found.candidate_id)?;
        let positions = found
            .positions
            .into_iter()
            .filter(|position| *position < row.name.len())
            .collect();
        Some(CheckoutEntry::Row {
            row: found.candidate_id,
            positions,
        })
    }));
    if entries.len() == 2 {
        entries.push(CheckoutEntry::NoMatches);
    }
    entries
}

fn exact_rank(name: &str, query: &str) -> i32 {
    if name.eq_ignore_ascii_case(query) {
        0
    } else if name.len() >= query.len()
        && name
            .get(..query.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(query))
    {
        1
    } else {
        2
    }
}

pub(crate) async fn next_free_worktree_path(
    fs: &dyn Fs,
    mut request: NewWorktreeRequest,
) -> NewWorktreeRequest {
    let Some(parent) = request.path.parent().map(Path::to_path_buf) else {
        return request;
    };
    let folder = request
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| request.branch_name().to_string());
    let mut suffix = 2usize;
    while matches!(
        check_worktree_path(fs, &request.path).await,
        PathStatus::NotEmpty | PathStatus::NotADirectory
    ) {
        request.path = parent.join(format!("{folder}-{suffix}"));
        suffix += 1;
    }
    request
}

impl AgentsWindow {
    fn checkout_picker_data(&self, weak_this: &WeakEntity<Self>, cx: &App) -> CheckoutPickerData {
        let anchor_path = self
            .checkouts
            .worktrees
            .iter()
            .find(|worktree| worktree.is_main)
            .map(|worktree| worktree.path.clone())
            .or_else(|| self.checkouts.work_directory.clone())
            .or_else(|| self.selected_folder.clone())
            .unwrap_or_default();
        let snapshot = CheckoutSnapshot {
            branches: self.checkouts.branches.clone(),
            worktrees: self.checkouts.worktrees.clone(),
            missing_worktrees: self.checkouts.missing_worktrees.clone(),
            folder: self.selected_folder.clone(),
            work_directory: self.checkouts.work_directory.clone(),
            real_work_directory: self.checkouts.real_work_directory.clone(),
            anchor_path: anchor_path.clone(),
            default_location: remembered_choices(&anchor_path, cx)
                .location
                .map(PathBuf::from)
                .or_else(|| default_location(&anchor_path, cx)),
        };
        let (rows, branch_rows) = checkout_rows(&snapshot);
        let current = match self.checkout_mode {
            CheckoutMode::Local => CheckoutAction::Local,
            CheckoutMode::NewWorktree => CheckoutAction::NewWorktree,
            CheckoutMode::ExistingWorktree => self
                .selected_worktree
                .clone()
                .map(CheckoutAction::ExistingWorktree)
                .unwrap_or(CheckoutAction::Local),
            CheckoutMode::BranchWorktree => self
                .selected_branch_worktree
                .clone()
                .map(CheckoutAction::BranchWorktree)
                .unwrap_or(CheckoutAction::Local),
        };
        let local_detail = match self.checkouts.current_branch() {
            Some(branch) => Some(format!("in this folder · {branch}").into()),
            None => Some(SharedString::new_static("in this folder")),
        };
        let problem = if let Some(error) = &self.checkouts.branches_error {
            Some(error.clone())
        } else if self.checkouts_folder != self.selected_folder {
            Some(SharedString::new_static("Loading branches and worktrees…"))
        } else {
            None
        };
        let on_retry = self.checkouts.branches_error.as_ref().map(|_| {
            let weak_this = weak_this.clone();
            Rc::new(move |cx: &mut App| {
                let weak_this = weak_this.clone();
                cx.defer(move |cx| {
                    weak_this
                        .update(cx, |this, cx| {
                            if let Some(folder) = this.selected_folder.clone() {
                                this.read_checkouts(folder, cx);
                            }
                        })
                        .ok();
                });
            }) as Rc<dyn Fn(&mut App)>
        });
        CheckoutPickerData {
            rows,
            branch_rows,
            current,
            local_detail,
            problem,
            on_retry,
        }
    }

    pub(crate) fn checkout_menu_builder(
        weak_this: WeakEntity<Self>,
    ) -> Rc<dyn Fn(&mut Window, &mut App) -> Option<Entity<Picker<CheckoutPickerDelegate>>>> {
        Rc::new(move |window, cx| {
            let data = weak_this
                .read_with(cx, |this, cx| this.checkout_picker_data(&weak_this, cx))
                .ok()?;
            let weak_this_for_pick = weak_this.clone();
            let on_pick: Rc<dyn Fn(CheckoutAction, &mut Window, &mut App)> =
                Rc::new(move |action, window, cx| {
                    weak_this_for_pick
                        .update(cx, |this, cx| this.choose_checkout(action, window, cx))
                        .ok();
                });
            let delegate = CheckoutPickerDelegate::new(
                data.rows,
                data.branch_rows,
                data.current,
                data.local_detail,
                on_pick,
                data.problem,
                data.on_retry,
            );
            let picker = cx.new(|cx| {
                Picker::list(delegate, window, cx)
                    .popover()
                    .initial_width(RelativeWidth::pixels(px(416.)))
                    .max_height(RelativeHeight::pixels(px(448.)))
            });
            weak_this
                .update(cx, |this, _| {
                    this.checkout_picker = Some(picker.downgrade());
                })
                .ok();
            Some(picker)
        })
    }

    pub(crate) fn refresh_open_checkout_menu(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.checkout_menu.is_deployed() {
            return;
        }
        let weak_this = cx.weak_entity();
        let window_handle = self.window_handle;
        let checkout_menu = self.checkout_menu.clone();
        cx.defer(move |cx| {
            cx.update_window(window_handle, |_, window, cx| {
                let data = weak_this
                    .read_with(cx, |this, cx| this.checkout_picker_data(&weak_this, cx))
                    .ok();
                let picker = weak_this
                    .read_with(cx, |this, _| this.checkout_picker.clone())
                    .ok()
                    .flatten();
                match (picker, data) {
                    (Some(picker), Some(data)) => {
                        picker
                            .update(cx, |picker, cx| {
                                if picker.delegate.replace_with(data) {
                                    picker.refresh(window, cx);
                                }
                            })
                            .ok();
                    }
                    _ => {
                        let builder = Self::checkout_menu_builder(weak_this.clone());
                        checkout_menu.refresh_menu(window, cx, builder);
                    }
                }
            })
            .log_err();
        });
    }

    fn choose_checkout(
        &mut self,
        action: CheckoutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            CheckoutAction::Local => self.set_checkout_mode(CheckoutMode::Local, None, window, cx),
            CheckoutAction::NewWorktree => {
                self.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx)
            }
            CheckoutAction::ExistingWorktree(path) => {
                self.set_checkout_mode(CheckoutMode::ExistingWorktree, Some(path), window, cx)
            }
            CheckoutAction::BranchWorktree(request) => {
                self.checkout_mode = CheckoutMode::BranchWorktree;
                self.selected_worktree = None;
                self.selected_branch_worktree = Some(request);
                self.error = None;
                self.failed_fetch = None;
                self.refused_worktree = None;
                cx.notify();
            }
        }
    }
}
