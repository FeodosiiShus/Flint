mod application_menu;
mod title_bar_settings;
mod toolbar_widgets;

use crate::application_menu::{ApplicationMenu, show_menus};
use git_ui_core::worktree_picker::WorktreePicker;
pub use platform_title_bar::{
    self, DraggedWindowTab, MergeAllWindows, MoveTabToNewWindow, PlatformTitleBar,
    ShowNextWindowTab, ShowPreviousWindowTab,
};
use project::{linked_worktree_short_name, repo_identity_path_if_local};

#[cfg(not(target_os = "macos"))]
use crate::application_menu::{
    ActivateDirection, ActivateMenuLeft, ActivateMenuRight, OpenApplicationMenu,
};

use git::repository::RepositoryOperation;
use git::status::GitSummary;
use gpui::{
    AnyElement, App, ClickEvent, Context, DismissEvent, Entity, EntityId, Focusable,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Point,
    Render, Styled, Subscription, Task, TaskExt as _, WeakEntity, Window, actions, anchored,
    deferred, div, px,
};
use project::{
    Project,
    git_store::{GitStore, GitStoreEvent, RepositoryEvent, RepositoryId},
    project_settings::ProjectSettings,
    trusted_worktrees::TrustedWorktrees,
};
use settings::Settings as _;
use std::collections::HashMap;

use std::path::Path;
use title_bar_settings::TitleBarSettings;
pub use toolbar_widgets::SEARCH_FIELD_DEBUG_SELECTOR;
use toolbar_widgets::{
    TOOLBAR_CONTROL_GROUP, ToolbarSearchField, ToolbarWidget, toolbar_widget_icon_color,
    upstream_tracking,
};
use ui::{
    ActivityIndicator, ActivityIndicatorKind, ChromeRegion, CloseButton, CloseButtonSize,
    ContextMenu, ContextMenuEntry, IslandMetrics, LoadingGate, PopoverMenu, StyledSurface as _,
    TintColor, ToolbarWidgetColors, Tooltip, prelude::*, utils::platform_title_bar_height,
};
use util::{ResultExt, paths::PathExt as _};
use workspace::{
    AccessibleMode, AgentActivity, MultiWorkspace, MultiWorkspaceEvent, ProjectTab,
    ToggleWorktreeSecurity, Workspace,
};

// `GitBranchPresentation.DEFAULT_MAX_BRANCH_NAME_LENGTH`.
const MAX_BRANCH_NAME_LENGTH: usize = 80;
const MAX_SHORT_SHA_LENGTH: usize = 8;
const PROJECT_TABS_DEBUG_SELECTOR: &str = "title_bar_project_tabs";
// Like IntelliJ's `WindowTabsComponent`, the tabs share the free width equally, but here only
// the row after Search Everywhere, so a tab is never wider than a comfortable title. The close
// button sits on the left in its own slot, mirrored on the right so the title stays centered
// and never touches it.
const PROJECT_TABS_GAP: Pixels = px(10.);
const VERSION_CONTROL_WIDGET_GAP: Pixels = px(8.);
const VERSION_CONTROL_SLOT_WIDTH: Pixels = px(240.);
const VERSION_CONTROL_SLOT_MIN_WIDTH: Pixels = px(120.);
const VERSION_CONTROL_SLOT_SHRINK: f32 = 1000.;
const PROJECT_TABS_GROW: f32 = 1000.;
const RESERVED_PROJECT_TABS: usize = 3;
const PROJECT_TAB_MIN_WIDTH: Pixels = px(72.);
const PROJECT_TAB_MAX_WIDTH: Pixels = px(220.);
const PROJECT_TAB_PADDING_X: Pixels = px(6.);
const PROJECT_TAB_CLOSE_SLOT: Pixels = px(20.);
const PROJECT_TAB_CLOSE_GAP: Pixels = px(6.);
// `IslandsUICustomization.paintProjectTab`: the fill is inset 1 px from the tab's sides, and
// the separator between two plain tabs is inset 5 px from the top and bottom.
const PROJECT_TAB_FILL_INSET: Pixels = px(1.);
const PROJECT_TAB_SEPARATOR_INSET: Pixels = px(5.);
// `mac.window.tabs.close.title`
const PROJECT_TAB_CLOSE_TOOLTIP: &str =
    "Click to close this tab. Option-click to close all tabs except this one";
const WORKTREE_AND_BRANCH_DEBUG_SELECTOR: &str = "title_bar_worktree_and_branch";
const VERSION_CONTROL_SETUP_DEBUG_SELECTOR: &str = "title_bar_version_control_setup";
const DETACHED_HEAD_TOOLTIP: &str = "Git: Detached HEAD doesn't point to any branch";
const REBASE_IN_PROGRESS_TOOLTIP: &str = "Git: Rebase in progress";

#[derive(Clone, Copy, Debug, PartialEq)]
struct ProjectTabMetrics {
    close_slot: Pixels,
    tab_padding_x: Pixels,
    tab_close_gap: Pixels,
    tab_min_width: Pixels,
    tab_max_width: Pixels,
    tab_fill_inset: Pixels,
    tabs_gap: Pixels,
}

impl ProjectTabMetrics {
    fn scaled(icon_scale: f32) -> Self {
        Self {
            close_slot: PROJECT_TAB_CLOSE_SLOT * icon_scale,
            tab_padding_x: PROJECT_TAB_PADDING_X * icon_scale,
            tab_close_gap: PROJECT_TAB_CLOSE_GAP * icon_scale,
            tab_min_width: PROJECT_TAB_MIN_WIDTH * icon_scale,
            tab_max_width: PROJECT_TAB_MAX_WIDTH * icon_scale,
            tab_fill_inset: PROJECT_TAB_FILL_INSET * icon_scale,
            tabs_gap: PROJECT_TABS_GAP * icon_scale,
        }
    }
}

fn linked_worktree_name_anchor<'a>(
    main_worktree_path: Option<&'a Path>,
    repository_identity_path: Option<&'a Path>,
    is_linked_worktree: bool,
) -> Option<&'a Path> {
    main_worktree_path.or_else(|| {
        is_linked_worktree
            .then_some(repository_identity_path)
            .flatten()
    })
}

actions!(
    collab,
    [
        /// Switches to a different git branch.
        SwitchBranch,
    ]
);

pub fn init(cx: &mut App) {
    platform_title_bar::PlatformTitleBar::init(cx);

    cx.observe_new(|workspace: &mut Workspace, window, cx| {
        let Some(window) = window else {
            return;
        };
        let multi_workspace = workspace.multi_workspace().cloned();
        let item = cx.new(|cx| TitleBar::new("title-bar", workspace, multi_workspace, window, cx));
        workspace.set_titlebar_item(item.into(), window, cx);

        #[cfg(not(target_os = "macos"))]
        workspace.register_action(|workspace, action: &OpenApplicationMenu, window, cx| {
            if let Some(titlebar) = workspace
                .titlebar_item()
                .and_then(|item| item.downcast::<TitleBar>().ok())
            {
                titlebar.update(cx, |titlebar, cx| {
                    if let Some(ref menu) = titlebar.application_menu {
                        menu.update(cx, |menu, cx| menu.open_menu(action, window, cx));
                    }
                });
            }
        });

        #[cfg(not(target_os = "macos"))]
        workspace.register_action(|workspace, _: &ActivateMenuRight, window, cx| {
            if let Some(titlebar) = workspace
                .titlebar_item()
                .and_then(|item| item.downcast::<TitleBar>().ok())
            {
                titlebar.update(cx, |titlebar, cx| {
                    if let Some(ref menu) = titlebar.application_menu {
                        menu.update(cx, |menu, cx| {
                            menu.navigate_menus_in_direction(ActivateDirection::Right, window, cx)
                        });
                    }
                });
            }
        });

        #[cfg(not(target_os = "macos"))]
        workspace.register_action(|workspace, _: &ActivateMenuLeft, window, cx| {
            if let Some(titlebar) = workspace
                .titlebar_item()
                .and_then(|item| item.downcast::<TitleBar>().ok())
            {
                titlebar.update(cx, |titlebar, cx| {
                    if let Some(ref menu) = titlebar.application_menu {
                        menu.update(cx, |menu, cx| {
                            menu.navigate_menus_in_direction(ActivateDirection::Left, window, cx)
                        });
                    }
                });
            }
        });
    })
    .detach();
}

pub struct TitleBar {
    platform_titlebar: Entity<PlatformTitleBar>,
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    multi_workspace: Option<WeakEntity<MultiWorkspace>>,
    application_menu: Option<Entity<ApplicationMenu>>,
    hovered_project_tab: Option<EntityId>,
    project_tab_menu: Option<ProjectTabMenu>,
    repository_states: HashMap<RepositoryId, RepositoryWidgetState>,
    repository_state_tasks: HashMap<RepositoryId, Task<()>>,
    head_tags: HashMap<RepositoryId, HeadTagLookup>,
    worktree_creation: LoadingGate,
    _subscriptions: Vec<Subscription>,
}

/// The tag a detached HEAD was found on, for the commit it was looked up at.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeadTagLookup {
    head_sha: Option<SharedString>,
    tag: Option<SharedString>,
}

/// Listing tags runs git, so a detached HEAD reuses the tag found for the same commit when only
/// the working tree's statuses changed. `None` when the tags have to be listed.
fn reusable_head_tag(
    lookup: Option<&HeadTagLookup>,
    head_sha: Option<&SharedString>,
) -> Option<Option<SharedString>> {
    lookup
        .filter(|lookup| lookup.head_sha.as_ref() == head_sha)
        .map(|lookup| lookup.tag.clone())
}

/// What the branch widget shows beyond the branch, which git reports only asynchronously.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RepositoryWidgetState {
    operation: Option<RepositoryOperation>,
    head_tag: Option<SharedString>,
    rebased_branch: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchWidgetIcon {
    /// The branch widget's own icon, which may show the working tree status.
    Branch,
    Warning,
    Tag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchWidgetTooltip {
    Branch,
    DetachedHead,
    RebaseInProgress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BranchWidgetPresentation {
    text: String,
    icon: BranchWidgetIcon,
    tooltip: BranchWidgetTooltip,
}

/// `GitBranchUtil.getDisplayableBranchText` and `GitCurrentBranchPresenter`: an operation in
/// progress prefixes the branch, and a detached HEAD shows the tag it is on or its short hash.
fn branch_widget_presentation(
    branch: Option<&str>,
    short_sha: Option<&str>,
    state: &RepositoryWidgetState,
) -> Option<BranchWidgetPresentation> {
    let truncate = |name: &str| git_ui_core::truncate_branch_name(name, MAX_BRANCH_NAME_LENGTH);
    if let Some(operation) = state.operation {
        // HEAD is detached while a rebase runs, so the rebased branch comes from git's files.
        let rebased_branch = state
            .rebased_branch
            .as_deref()
            .filter(|_| operation == RepositoryOperation::Rebase);
        let name = branch
            .or(rebased_branch)
            .map(truncate)
            .or_else(|| short_sha.map(str::to_string))?;
        let (text, tooltip) = match operation {
            RepositoryOperation::Merge => (format!("Merging {name}"), BranchWidgetTooltip::Branch),
            RepositoryOperation::Rebase => (
                format!("Rebasing {name}"),
                BranchWidgetTooltip::RebaseInProgress,
            ),
            RepositoryOperation::CherryPick => (
                format!("Cherry-picking in {name}"),
                BranchWidgetTooltip::Branch,
            ),
            RepositoryOperation::Revert => {
                (format!("Reverting in {name}"), BranchWidgetTooltip::Branch)
            }
        };
        let tooltip = if branch.is_none() && tooltip == BranchWidgetTooltip::Branch {
            BranchWidgetTooltip::DetachedHead
        } else {
            tooltip
        };
        return Some(BranchWidgetPresentation {
            text,
            icon: BranchWidgetIcon::Warning,
            tooltip,
        });
    }
    if let Some(branch) = branch {
        return Some(BranchWidgetPresentation {
            text: truncate(branch),
            icon: BranchWidgetIcon::Branch,
            tooltip: BranchWidgetTooltip::Branch,
        });
    }
    if let Some(tag) = &state.head_tag {
        return Some(BranchWidgetPresentation {
            text: truncate(tag),
            icon: BranchWidgetIcon::Tag,
            tooltip: BranchWidgetTooltip::DetachedHead,
        });
    }
    short_sha.map(|short_sha| BranchWidgetPresentation {
        text: short_sha.to_string(),
        icon: BranchWidgetIcon::Warning,
        tooltip: BranchWidgetTooltip::DetachedHead,
    })
}

/// The context menu of a project tab, like the one of IntelliJ's window tabs.
struct ProjectTabMenu {
    workspace_id: EntityId,
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    _subscription: Subscription,
}

/// A project tab being dragged to another place in the strip.
#[derive(Clone)]
struct DraggedProjectTab {
    workspace: Entity<Workspace>,
    title: SharedString,
}

impl Render for DraggedProjectTab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .h(ui::utils::title_bar_widget_height(cx))
            .min_w(PROJECT_TAB_MIN_WIDTH)
            .px(PROJECT_TAB_PADDING_X + PROJECT_TAB_CLOSE_SLOT + PROJECT_TAB_CLOSE_GAP)
            .justify_center()
            .popup_surface(cx)
            .font_ui(cx)
            .child(Label::new(self.title.clone()))
    }
}

impl Render for TitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.multi_workspace.is_none() {
            if let Some(mw) = self
                .workspace
                .upgrade()
                .and_then(|ws| ws.read(cx).multi_workspace().cloned())
            {
                self.observe_multi_workspace(&mw, cx);
                self.multi_workspace = Some(mw.clone());
                self.platform_titlebar.update(cx, |titlebar, _cx| {
                    titlebar.set_multi_workspace(mw);
                });
            }
        }

        let title_bar_settings = *TitleBarSettings::get_global(cx);
        let button_layout = title_bar_settings.button_layout;
        let is_git_enabled = ProjectSettings::get_global(cx).git.enabled.status;

        let show_menus = show_menus(cx);

        let mut project_name = None;
        let mut repository = None;
        let mut linked_worktree_name = None;
        if let Some(worktree) = self.effective_active_worktree(cx) {
            repository = self.get_repository_for_worktree(&worktree, cx);
            project_name = worktree
                .read(cx)
                .root_name()
                .file_name()
                .map(|name| SharedString::from(name.to_string()));
            if let Some(repo) = &repository {
                let repo = repo.read(cx);
                let identity_fallback =
                    repo_identity_path_if_local(&repo.common_dir_abs_path, repo.path_style);
                linked_worktree_name = linked_worktree_name_anchor(
                    repo.main_worktree_abs_path(),
                    identity_fallback,
                    repo.is_linked_worktree(),
                )
                .and_then(|name_anchor_path| {
                    linked_worktree_short_name(
                        name_anchor_path,
                        repo.work_directory_abs_path.as_ref(),
                    )
                })
                .or_else(|| {
                    repo.is_linked_worktree()
                        .then_some(project_name.clone())
                        .flatten()
                });
            }
        }

        // IntelliJ keeps its VCS widget in a project without version control, as a
        // "Version Control" combo that offers to create a repository.
        let show_version_control_setup = project_name.is_some()
            && repository.is_none()
            && is_git_enabled
            && title_bar_settings.show_branch_name;

        let end_inset = IslandMetrics::current(cx).column_gap;
        let icon_scale = ui::chrome_icon_scale(ChromeRegion::TitleBar, cx).unwrap_or(1.);
        let project_tabs = self.render_project_tabs(cx);
        let project_items = h_flex()
            .h_full()
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .map(|title_bar| {
                let mut render_project_items = true;
                title_bar
                    .when_some(
                        self.application_menu.clone().filter(|_| !show_menus),
                        |title_bar, menu| {
                            // Hide the project/branch items to make room when the
                            // menu bar is expanded -- except in accessible mode,
                            // where the menu bar is always expanded but those
                            // controls must still remain reachable.
                            render_project_items &= !menu
                                .update(cx, |menu, cx| menu.all_menus_shown(cx))
                                || cx.accessible_mode();
                            title_bar.child(menu)
                        },
                    )
                    .children(self.render_restricted_mode(cx))
                    .when(render_project_items, |title_bar| {
                        title_bar
                            .when(title_bar_settings.show_search_button, |title_bar| {
                                title_bar.child(Self::render_search_everywhere_field())
                            })
                            .children(project_tabs)
                            .child(
                                h_flex()
                                    .flex_basis(VERSION_CONTROL_SLOT_WIDTH * icon_scale)
                                    .flex_grow_1()
                                    .flex_shrink(VERSION_CONTROL_SLOT_SHRINK)
                                    .min_w(VERSION_CONTROL_SLOT_MIN_WIDTH * icon_scale)
                                    .justify_end()
                                    .pl(VERSION_CONTROL_WIDGET_GAP)
                                    .pr(end_inset)
                                    .when_some(
                                        repository.filter(|_| is_git_enabled),
                                        |end, repository| {
                                            end.children(self.render_worktree_and_branch(
                                                repository,
                                                linked_worktree_name,
                                                cx,
                                            ))
                                        },
                                    )
                                    .when(show_version_control_setup, |end| {
                                        end.child(Self::render_version_control_setup())
                                    }),
                            )
                    })
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .into_any_element();

        if show_menus {
            self.platform_titlebar.update(cx, |this, _| {
                this.set_button_layout(button_layout);
                this.set_children(
                    self.application_menu
                        .clone()
                        .map(|menu| menu.into_any_element()),
                );
            });

            let height = platform_title_bar_height(window, cx);
            let content_opacity = ui::frame_content_opacity(window.is_window_active());

            v_flex()
                .w_full()
                .child(self.platform_titlebar.clone().into_any_element())
                .child(
                    h_flex().h(height).pl_2().w_full().child(
                        h_flex()
                            .size_full()
                            .opacity(content_opacity)
                            .child(project_items),
                    ),
                )
                .into_any_element()
        } else {
            self.platform_titlebar.update(cx, |this, _| {
                this.set_button_layout(button_layout);
                this.set_children([project_items]);
            });
            self.platform_titlebar.clone().into_any_element()
        }
    }
}

impl TitleBar {
    pub fn new(
        id: impl Into<ElementId>,
        workspace: &Workspace,
        multi_workspace: Option<WeakEntity<MultiWorkspace>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project = workspace.project().clone();
        let git_store = project.read(cx).git_store().clone();

        let platform_style = PlatformStyle::platform();
        let application_menu = match platform_style {
            PlatformStyle::Mac => {
                if option_env!("ZED_USE_CROSS_PLATFORM_MENU").is_some() {
                    Some(cx.new(|cx| ApplicationMenu::new(window, cx)))
                } else {
                    None
                }
            }
            PlatformStyle::Linux | PlatformStyle::Windows => {
                Some(cx.new(|cx| ApplicationMenu::new(window, cx)))
            }
        };

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe(
            &workspace.weak_handle().upgrade().unwrap(),
            |this, workspace, cx| {
                let is_creating = workspace
                    .read(cx)
                    .active_worktree_creation()
                    .label
                    .is_some();
                this.worktree_creation.set_loading(is_creating, cx);
                cx.notify()
            },
        ));

        subscriptions.push(cx.subscribe(
            &git_store,
            move |this, git_store, event, cx| match event {
                GitStoreEvent::ActiveRepositoryChanged(_) | GitStoreEvent::RepositoryAdded => {
                    this.refresh_repository_states(&git_store, cx);
                    cx.notify();
                }
                GitStoreEvent::RepositoryUpdated(
                    id,
                    event @ (RepositoryEvent::StatusesChanged | RepositoryEvent::HeadChanged),
                    is_active,
                ) => {
                    let head_changed = matches!(event, RepositoryEvent::HeadChanged);
                    this.refresh_repository_state(&git_store, *id, head_changed, cx);
                    if *is_active {
                        cx.notify();
                    }
                }
                GitStoreEvent::RepositoryUpdated(_, _, true) => {
                    cx.notify();
                }
                GitStoreEvent::RepositoryRemoved(id) => {
                    this.repository_states.remove(id);
                    this.repository_state_tasks.remove(id);
                    this.head_tags.remove(id);
                }
                _ => {}
            },
        ));
        if let Some(workspace_entity) = workspace.weak_handle().upgrade() {
            subscriptions.push(cx.subscribe(
                &workspace_entity,
                |_, _, event: &workspace::Event, cx| {
                    if matches!(event, workspace::Event::WorktreeCreationChanged) {
                        cx.notify();
                    }
                },
            ));
        }
        subscriptions.push(cx.observe_global::<AgentActivity>(|_, cx| cx.notify()));
        subscriptions.push(cx.observe_button_layout_changed(window, |_, _, cx| cx.notify()));
        if let Some(trusted_worktrees) = TrustedWorktrees::try_get_global(cx) {
            subscriptions.push(cx.subscribe(&trusted_worktrees, |_, _, _, cx| {
                cx.notify();
            }));
        }

        let platform_titlebar = cx.new(|cx| {
            let mut titlebar = PlatformTitleBar::new(id, cx);
            if let Some(mw) = multi_workspace.clone() {
                titlebar = titlebar.with_multi_workspace(mw);
            }
            titlebar
        });

        let mut this = Self {
            platform_titlebar,
            application_menu,
            workspace: workspace.weak_handle(),
            multi_workspace: multi_workspace.clone(),
            project,
            hovered_project_tab: None,
            project_tab_menu: None,
            repository_states: HashMap::default(),
            repository_state_tasks: HashMap::default(),
            head_tags: HashMap::default(),
            worktree_creation: LoadingGate::new(),
            _subscriptions: subscriptions,
        };
        if let Some(multi_workspace) = multi_workspace {
            this.observe_multi_workspace(&multi_workspace, cx);
        }
        this.refresh_repository_states(&git_store, cx);
        this
    }

    fn refresh_repository_states(&mut self, git_store: &Entity<GitStore>, cx: &mut Context<Self>) {
        let ids: Vec<RepositoryId> = git_store.read(cx).repositories().keys().copied().collect();
        for id in ids {
            self.refresh_repository_state(git_store, id, true, cx);
        }
    }

    /// Reads the operation in progress, and the tag a detached HEAD is on, for the branch widget.
    fn refresh_repository_state(
        &mut self,
        git_store: &Entity<GitStore>,
        id: RepositoryId,
        head_changed: bool,
        cx: &mut Context<Self>,
    ) {
        // Remote repositories cannot report an operation in progress.
        if !git_store.read(cx).is_local() {
            return;
        }
        let Some(repository) = git_store.read(cx).repositories().get(&id).cloned() else {
            return;
        };
        let head_sha = repository
            .read(cx)
            .head_commit
            .as_ref()
            .map(|commit| commit.sha.clone());
        // A refresh for a moved HEAD can be replaced by one for statuses before it lists the
        // tags, so the lookup is dropped up front rather than when the new one arrives.
        if head_changed {
            self.head_tags.remove(&id);
        }
        let detached = repository.read(cx).branch.is_none();
        // Only a detached HEAD shows a tag.
        let known_head_tag = if detached {
            reusable_head_tag(self.head_tags.get(&id), head_sha.as_ref())
        } else {
            Some(None)
        };
        let (operation, tags, rebased_branch) = repository.update(cx, |repository, _| {
            let tags = known_head_tag.is_none().then(|| repository.tags());
            let rebased_branch = detached.then(|| repository.rebased_branch());
            (repository.operation_in_progress(), tags, rebased_branch)
        });
        let task = cx.spawn(async move |this, cx| {
            let operation = operation
                .await
                .ok()
                .and_then(|result| result.log_err())
                .flatten();
            let head_tag_lookup = match tags {
                Some(tags) => tags
                    .await
                    .ok()
                    .and_then(|result| result.log_err())
                    .map(|tags| HeadTagLookup {
                        tag: tags
                            .into_iter()
                            .find(|tag| Some(&tag.commit_sha) == head_sha.as_ref())
                            .map(|tag| tag.name),
                        head_sha: head_sha.clone(),
                    }),
                None => None,
            };
            let head_tag = match &head_tag_lookup {
                Some(lookup) => lookup.tag.clone(),
                None => known_head_tag.flatten(),
            };
            let rebased_branch = match rebased_branch {
                Some(rebased_branch) if operation == Some(RepositoryOperation::Rebase) => {
                    rebased_branch
                        .await
                        .ok()
                        .and_then(|result| result.log_err())
                        .flatten()
                        .map(SharedString::from)
                }
                _ => None,
            };
            this.update(cx, |this, cx| {
                if let Some(lookup) = head_tag_lookup {
                    this.head_tags.insert(id, lookup);
                }
                let state = RepositoryWidgetState {
                    operation,
                    head_tag,
                    rebased_branch,
                };
                if this.repository_states.get(&id) != Some(&state) {
                    this.repository_states.insert(id, state);
                    cx.notify();
                }
            })
            .ok();
        });
        self.repository_state_tasks.insert(id, task);
    }

    /// The project tabs show every project of the window, so they redraw whenever the window
    /// adds, removes, reorders or switches its projects.
    fn observe_multi_workspace(
        &mut self,
        multi_workspace: &WeakEntity<MultiWorkspace>,
        cx: &mut Context<Self>,
    ) {
        if let Some(multi_workspace) = multi_workspace.upgrade() {
            self._subscriptions
                .push(cx.observe(&multi_workspace, |_, _, cx| cx.notify()));
            // While another project is shown this title bar is not drawn, so the mouse-leave
            // of a tab clicked in it never arrives and its hover would stick.
            self._subscriptions.push(cx.subscribe(
                &multi_workspace,
                |this, _, event: &MultiWorkspaceEvent, cx| {
                    if let MultiWorkspaceEvent::ActiveWorkspaceChanged { .. } = event {
                        this.hovered_project_tab = None;
                        this.project_tab_menu = None;
                        cx.notify();
                    }
                },
            ));
        }
    }

    /// Returns the worktree to display in the title bar.
    /// - Prefer the worktree owning the project's active repository
    /// - Fall back to the first visible worktree
    pub fn effective_active_worktree(&self, cx: &App) -> Option<Entity<project::Worktree>> {
        let project = self.project.read(cx);

        if let Some(repo) = project.active_repository(cx) {
            let repo = repo.read(cx);
            let repo_path = &repo.work_directory_abs_path;

            for worktree in project.visible_worktrees(cx) {
                let worktree_path = worktree.read(cx).abs_path();
                if worktree_path == *repo_path || worktree_path.starts_with(repo_path.as_ref()) {
                    return Some(worktree);
                }
            }
        }

        project.visible_worktrees(cx).next()
    }

    fn get_repository_for_worktree(
        &self,
        worktree: &Entity<project::Worktree>,
        cx: &App,
    ) -> Option<Entity<project::git_store::Repository>> {
        let project = self.project.read(cx);
        let git_store = project.git_store().read(cx);
        let worktree_path = worktree.read(cx).abs_path();

        git_store
            .repositories()
            .values()
            .filter(|repo| {
                let repo_path = &repo.read(cx).work_directory_abs_path;
                worktree_path == *repo_path || worktree_path.starts_with(repo_path.as_ref())
            })
            .max_by_key(|repo| repo.read(cx).work_directory_abs_path.as_os_str().len())
            .cloned()
    }

    pub fn render_restricted_mode(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let has_restricted_worktrees =
            TrustedWorktrees::has_restricted_worktrees(&self.project.read(cx).worktree_store(), cx);
        if !has_restricted_worktrees {
            return None;
        }

        let button = Button::new("restricted_mode_trigger", "Restricted Mode")
            .style(ButtonStyle::Tinted(TintColor::Warning))
            .label_size(LabelSize::Small)
            .color(Color::Warning)
            .chrome_region(ui::ChromeRegion::TitleBar)
            .start_icon(
                Icon::new(IconName::Warning)
                    .size(IconSize::Small)
                    .color(Color::Warning),
            )
            .tooltip(|_, cx| {
                Tooltip::with_meta(
                    "You're in Restricted Mode",
                    Some(&ToggleWorktreeSecurity),
                    "Mark this project as trusted and unlock all features",
                    cx,
                )
            })
            .on_click({
                cx.listener(move |this, _, window, cx| {
                    this.workspace
                        .update(cx, |workspace, cx| {
                            workspace.show_worktree_trust_security_modal(true, window, cx)
                        })
                        .log_err();
                })
            });

        if ui::utils::MACOS_SDK_26_OR_LATER {
            // Make up for Tahoe's traffic light buttons having less spacing around them
            Some(div().child(button).ml_0p5().into_any_element())
        } else {
            Some(button.into_any_element())
        }
    }

    /// IntelliJ's Islands window tabs, one per project of the window, in the main toolbar row
    /// left of the VCS widget (`WindowTabsComponent`, `IslandsUICustomization.paintProjectTab`).
    fn render_project_tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let multi_workspace = self.multi_workspace.as_ref()?.upgrade()?;
        let (tabs, active_workspace) = {
            let multi_workspace = multi_workspace.read(cx);
            (
                multi_workspace.project_tabs(cx),
                multi_workspace.workspace().clone(),
            )
        };
        if tabs.is_empty() {
            return None;
        }

        let hover_background = ToolbarWidgetColors::on_frame(cx).hover;
        let separator_color = workspace::stripe_separator_color(cx.theme().appearance().is_light());
        let height = ui::utils::title_bar_widget_height(cx);
        let icon_scale = ui::chrome_icon_scale(ChromeRegion::TitleBar, cx).unwrap_or(1.);
        let metrics = ProjectTabMetrics::scaled(icon_scale);
        let close_slot = metrics.close_slot;
        let tab_padding_x = metrics.tab_padding_x;
        let tab_close_gap = metrics.tab_close_gap;
        let tab_min_width = metrics.tab_min_width;
        let tab_max_width = metrics.tab_max_width;
        let tab_fill_inset = metrics.tab_fill_inset;
        let tabs_gap = metrics.tabs_gap;
        let reserved_width = tab_min_width * tabs.len().min(RESERVED_PROJECT_TABS) as f32;
        let tabs_max_width = tab_max_width * tabs.len() as f32;
        let menu_workspace_id = self.project_tab_menu.as_ref().map(|menu| menu.workspace_id);
        let highlighted = |tab: &ProjectTab| {
            let id = tab.workspace.entity_id();
            tab.workspace == active_workspace
                || Some(id) == self.hovered_project_tab
                || Some(id) == menu_workspace_id
        };
        let separator_after =
            project_tab_separators(&tabs.iter().map(highlighted).collect::<Vec<_>>());
        let shows_close_button: Vec<bool> = tabs
            .iter()
            .map(|tab| {
                let id = Some(tab.workspace.entity_id());
                id == self.hovered_project_tab || id == menu_workspace_id
            })
            .collect();

        let weak_multi_workspace = multi_workspace.downgrade();
        let tab_elements = tabs
            .into_iter()
            .zip(separator_after)
            .zip(shows_close_button)
            .map(|((tab, separator_after), shows_close_button)| {
                let workspace_id = tab.workspace.entity_id();
                let is_active = tab.workspace == active_workspace;
                let is_hovered = Some(workspace_id) == self.hovered_project_tab
                    || Some(workspace_id) == menu_workspace_id;
                let tooltip = project_widget_tooltip(&tab.title, Some(tab.path.as_ref()));
                let debug_title = tab.title.clone();
                let close_debug_title = tab.title.clone();
                let label_debug_title = tab.title.clone();
                let activity_debug_title = tab.title.clone();
                let agent_activity = cx
                    .try_global::<AgentActivity>()
                    .and_then(|activity| activity.workspace_activity(tab.workspace.read(cx), cx));
                let dragged = DraggedProjectTab {
                    workspace: tab.workspace.clone(),
                    title: tab.title.clone(),
                };

                let close_button = shows_close_button.then(|| {
                    let multi_workspace = weak_multi_workspace.clone();
                    let workspace = tab.workspace.clone();
                    div()
                        .debug_selector(move || format!("PROJECT_TAB_CLOSE-{close_debug_title}"))
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            CloseButton::new(
                                ("project_tab_close", workspace_id.as_u64()),
                                CloseButtonSize::Inline,
                            )
                            .scale(icon_scale)
                            .tooltip(Tooltip::text(PROJECT_TAB_CLOSE_TOOLTIP))
                            .on_click(
                                move |event: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    let workspace = workspace.clone();
                                    if event.modifiers().alt {
                                        update_multi_workspace_later(
                                            multi_workspace.clone(),
                                            window,
                                            cx,
                                            move |multi_workspace, window, cx| {
                                                multi_workspace
                                                    .close_other_workspaces(&workspace, window, cx)
                                                    .detach_and_log_err(cx);
                                            },
                                        );
                                    } else {
                                        close_project_tab(
                                            multi_workspace.clone(),
                                            workspace,
                                            window,
                                            cx,
                                        );
                                    }
                                },
                            ),
                        )
                });

                let pill = h_flex()
                    .id(("project_tab", workspace_id.as_u64()))
                    .debug_selector(move || format!("PROJECT_TAB-{debug_title}"))
                    .size_full()
                    .relative()
                    .group(TOOLBAR_CONTROL_GROUP)
                    .min_w_0()
                    .px(tab_padding_x)
                    .gap(tab_close_gap)
                    .rounded(ui::GLASS_RADIUS_MEDIUM)
                    .when(is_active, |pill| {
                        pill.child(ui::frame_control_layer(
                            SharedString::new_static(TOOLBAR_CONTROL_GROUP),
                            false,
                            cx,
                        ))
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .rounded(ui::GLASS_RADIUS_MEDIUM)
                                .group_drag_over::<DraggedProjectTab>(
                                    TOOLBAR_CONTROL_GROUP,
                                    |style| style.bg(cx.theme().colors().drop_target_background),
                                ),
                        )
                    })
                    .when(!is_active && is_hovered, |pill| pill.bg(hover_background))
                    .cursor_pointer()
                    .tooltip(Tooltip::text(tooltip))
                    .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                        if *hovered {
                            this.hovered_project_tab = Some(workspace_id);
                        } else if this.hovered_project_tab == Some(workspace_id) {
                            this.hovered_project_tab = None;
                        }
                        cx.notify();
                    }))
                    .on_click({
                        let multi_workspace = weak_multi_workspace.clone();
                        let workspace = tab.workspace.clone();
                        move |_, window, cx| {
                            let workspace = workspace.clone();
                            // The click arrives in the title bar of the workspace being left,
                            // so the switch waits until this event is done with it.
                            update_multi_workspace_later(
                                multi_workspace.clone(),
                                window,
                                cx,
                                move |multi_workspace, window, cx| {
                                    multi_workspace.activate(workspace, None, window, cx);
                                },
                            );
                        }
                    })
                    .on_mouse_up(MouseButton::Middle, {
                        let multi_workspace = weak_multi_workspace.clone();
                        let workspace = tab.workspace.clone();
                        move |_, window, cx| {
                            cx.stop_propagation();
                            close_project_tab(
                                multi_workspace.clone(),
                                workspace.clone(),
                                window,
                                cx,
                            );
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener({
                            let workspace = tab.workspace.clone();
                            move |this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.deploy_project_tab_menu(
                                    workspace.clone(),
                                    event.position,
                                    window,
                                    cx,
                                );
                            }
                        }),
                    )
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    .drag_over::<DraggedProjectTab>(move |style, _, _, cx| {
                        style.bg(cx.theme().colors().drop_target_background)
                    })
                    .on_drop({
                        let multi_workspace = weak_multi_workspace.clone();
                        let target = tab.workspace.clone();
                        move |dragged: &DraggedProjectTab, _window, cx| {
                            multi_workspace
                                .update(cx, |multi_workspace, cx| {
                                    multi_workspace.move_workspace_to_tab_of(
                                        &dragged.workspace,
                                        &target,
                                        cx,
                                    );
                                })
                                .log_err();
                        }
                    })
                    .child(div().flex_none().size(close_slot).children(close_button))
                    .child(
                        h_flex()
                            .debug_selector(move || {
                                format!("PROJECT_TAB_LABEL-{label_debug_title}")
                            })
                            .flex_1()
                            .min_w_0()
                            .justify_center()
                            .overflow_hidden()
                            .child(
                                Label::new(tab.title)
                                    .color(if is_active {
                                        Color::Default
                                    } else {
                                        Color::Muted
                                    })
                                    .truncate(),
                            ),
                    )
                    // Mirrors the close slot, so the title is centered in the tab.
                    .child(
                        div()
                            .flex_none()
                            .size(close_slot)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when_some(agent_activity, |slot, kind| {
                                let label = match kind {
                                    ActivityIndicatorKind::Running => "SNAKE",
                                    ActivityIndicatorKind::Completed => "COMPLETED",
                                    ActivityIndicatorKind::NeedsAttention => "ATTENTION",
                                    ActivityIndicatorKind::Failed => "FAILED",
                                    ActivityIndicatorKind::Closed => "CLOSED",
                                };
                                slot.child(
                                    div()
                                        .debug_selector(move || {
                                            format!("PROJECT_TAB_{label}-{activity_debug_title}")
                                        })
                                        .child(ActivityIndicator::new(kind).size(IconSize::Small)),
                                )
                            }),
                    );

                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w(tab_min_width)
                    .max_w(tab_max_width)
                    .h(height)
                    .px(tab_fill_inset)
                    .child(pill)
                    .when(separator_after, |slot| {
                        slot.child(
                            div()
                                .absolute()
                                .right_0()
                                .top(PROJECT_TAB_SEPARATOR_INSET)
                                .bottom(PROJECT_TAB_SEPARATOR_INSET)
                                .w(px(1.))
                                .bg(separator_color),
                        )
                    })
            });

        let menu = self.project_tab_menu.as_ref().map(|menu| {
            deferred(
                anchored()
                    .position(menu.position)
                    .anchor(gpui::Anchor::TopLeft)
                    .child(menu.menu.clone()),
            )
            .with_priority(1)
        });

        Some(
            h_flex()
                .debug_selector(|| PROJECT_TABS_DEBUG_SELECTOR.into())
                .h(height)
                .flex_basis(reserved_width)
                .flex_grow(PROJECT_TABS_GROW)
                .flex_shrink_1()
                .min_w_0()
                .max_w(tabs_max_width)
                .ml(tabs_gap)
                .overflow_x_hidden()
                .children(tab_elements)
                .children(menu)
                .into_any_element(),
        )
    }

    fn deploy_project_tab_menu(
        &mut self,
        workspace: Entity<Workspace>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(multi_workspace) = self.multi_workspace.clone() else {
            return;
        };
        let workspace_id = workspace.entity_id();
        // Like `MoveProjectToNewWindow` and Open Recent's Open Projects, the actions that need
        // another tab are greyed with a single project, so moving it cannot leave an empty window.
        let has_other_tabs = multi_workspace.upgrade().is_some_and(|multi_workspace| {
            multi_workspace
                .read(cx)
                .project_tabs(cx)
                .iter()
                .any(|tab| tab.workspace != workspace)
        });
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            let close_workspace = workspace.clone();
            let close_multi_workspace = multi_workspace.clone();
            let other_workspace = workspace.clone();
            let other_multi_workspace = multi_workspace.clone();
            let move_workspace = workspace;
            let move_multi_workspace = multi_workspace;
            // `mac.window.tabs.close.tab`, `mac.window.tabs.close.other.tabs` and
            // `mac.window.tabs.move.tab`
            menu.entry("Close Tab", None, move |window, cx| {
                close_project_tab(
                    close_multi_workspace.clone(),
                    close_workspace.clone(),
                    window,
                    cx,
                );
            })
            .item(
                ContextMenuEntry::new("Close Other Tabs")
                    .disabled(!has_other_tabs)
                    .handler(move |window, cx| {
                        let workspace = other_workspace.clone();
                        update_multi_workspace_later(
                            other_multi_workspace.clone(),
                            window,
                            cx,
                            move |multi_workspace, window, cx| {
                                multi_workspace
                                    .close_other_workspaces(&workspace, window, cx)
                                    .detach_and_log_err(cx);
                            },
                        );
                    }),
            )
            .item(
                ContextMenuEntry::new("Move Tab to New Window")
                    .disabled(!has_other_tabs)
                    .handler(move |window, cx| {
                        let workspace = move_workspace.clone();
                        update_multi_workspace_later(
                            move_multi_workspace.clone(),
                            window,
                            cx,
                            move |multi_workspace, window, cx| {
                                multi_workspace
                                    .move_workspace_to_new_window(&workspace, window, cx)
                                    .detach_and_log_err(cx);
                            },
                        );
                    }),
            )
        });
        window.focus(&menu.focus_handle(cx), cx);
        let subscription = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.project_tab_menu.take();
            cx.notify();
        });
        self.project_tab_menu = Some(ProjectTabMenu {
            workspace_id,
            menu,
            position,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn render_version_control_setup() -> impl IntoElement {
        div()
            .debug_selector(|| VERSION_CONTROL_SETUP_DEBUG_SELECTOR.into())
            .min_w_0()
            .child(
                PopoverMenu::new("version-control-setup-menu")
                    .menu(|window, cx| {
                        Some(ContextMenu::build(window, cx, |menu, _, _| {
                            menu.action("Create Git Repository…", Box::new(git::Init))
                        }))
                    })
                    .trigger(
                        ToolbarWidget::text("version_control_setup_trigger", "Version Control")
                            .tab_index(0)
                            .tooltip(|_window, cx| {
                                Tooltip::simple("Configure a version control for the project", cx)
                            }),
                    )
                    .anchor(gpui::Anchor::TopRight),
            )
    }

    fn render_search_everywhere_field() -> impl IntoElement {
        ToolbarSearchField::new(
            "title_bar_search_field",
            // `action.SearchEverywhereToolbar.text`
            "Search everywhere",
            Box::new(zed_actions::search_everywhere::Toggle { tab: None }),
        )
    }

    fn render_worktree_and_branch(
        &self,
        repository: Entity<project::git_store::Repository>,
        linked_worktree_name: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let workspace = self.workspace.upgrade()?;
        let icon_color = toolbar_widget_icon_color(cx);

        let (presentation, branch_tooltip_name, root_name, upstream, incoming_outgoing, icon_info) = {
            let repo = repository.read(cx);
            let short_sha = repo
                .head_commit
                .as_ref()
                .map(|commit| short_sha(&commit.sha));
            let widget_state = self
                .repository_states
                .get(&repo.id)
                .cloned()
                .unwrap_or_default();
            let branch = repo.branch.as_ref().map(|branch| branch.name());
            let presentation =
                branch_widget_presentation(branch, short_sha.as_deref(), &widget_state);
            let branch_tooltip_name = branch.map(|name| name.to_string());
            // IntelliJ names the repository root in the tooltip when the project has several.
            let several_repositories = self
                .project
                .read(cx)
                .git_store()
                .read(cx)
                .repositories()
                .len()
                > 1;
            let root_name = several_repositories.then(|| repo.display_name());

            let tracking_status = repo
                .branch
                .as_ref()
                .and_then(|branch| branch.tracking_status());
            let upstream =
                tracking_status.and_then(|status| upstream_tracking(status.ahead, status.behind));
            let incoming_outgoing = tracking_status
                .and_then(|status| incoming_outgoing_tooltip(status.behind, status.ahead));

            let icon_info = branch_status_icon(repo.status_summary(), icon_color);

            (
                presentation,
                branch_tooltip_name,
                root_name,
                upstream,
                incoming_outgoing,
                icon_info,
            )
        };

        let settings = TitleBarSettings::get_global(cx);
        let effective_repository = Some(repository);

        let worktree_label: SharedString =
            linked_worktree_name.unwrap_or_else(|| SharedString::new_static("main"));

        let (creation_in_progress, is_switch) = self
            .workspace
            .upgrade()
            .map(|ws| {
                let creation = ws.read(cx).active_worktree_creation();
                (creation.label.clone(), creation.is_switch)
            })
            .filter(|_| self.worktree_creation.placeholder_visible())
            .unwrap_or((None, false));
        let is_creating = creation_in_progress.is_some();

        let display_label =
            worktree_display_label(&worktree_label, creation_in_progress.as_ref(), is_switch);

        let worktree_button = settings.show_worktree_name.then(|| {
            let project = self.project.clone();
            let workspace_handle = workspace.downgrade();
            PopoverMenu::new("worktree-picker-menu")
                .menu(move |window, cx| {
                    // When opened from the title bar, focus is on the trigger
                    // button (not a dock), so `focused_dock` is `None`. That's
                    // fine — there's no prior dock focus to restore.
                    Some(cx.new(|cx| {
                        WorktreePicker::new(project.clone(), workspace_handle.clone(), window, cx)
                    }))
                })
                .trigger(
                    ToolbarWidget::new(
                        "worktree_picker_trigger",
                        Icon::new(IconName::GitWorktree).color(icon_color),
                        display_label,
                    )
                    .tab_index(0)
                    .loading(is_creating)
                    .tooltip(move |_window, cx| {
                        Tooltip::with_meta(
                            "Worktree",
                            Some(&zed_actions::git::Worktree),
                            format!("Currently In Use: {}", worktree_label),
                            cx,
                        )
                    }),
                )
                .anchor(gpui::Anchor::TopRight)
        });

        let branch_picker = presentation.and_then(|presentation| {
            settings.show_branch_name.then(|| {
                let (branch_icon, branch_icon_color) = if settings.show_branch_status_icon {
                    icon_info
                } else {
                    (IconName::GitBranch, icon_color)
                };
                let tooltip_kind = presentation.tooltip;
                let trigger = match presentation.icon {
                    BranchWidgetIcon::Branch => ToolbarWidget::new(
                        "project_branch_trigger",
                        Icon::new(branch_icon).color(branch_icon_color),
                        presentation.text,
                    )
                    .upstream(upstream),
                    BranchWidgetIcon::Warning => ToolbarWidget::new(
                        "project_branch_trigger",
                        Icon::new(IconName::Warning).color(Color::Warning),
                        presentation.text,
                    ),
                    BranchWidgetIcon::Tag => ToolbarWidget::new(
                        "project_branch_trigger",
                        Icon::new(IconName::TagLabel).color(icon_color),
                        presentation.text,
                    ),
                }
                .tab_index(0)
                .tooltip(move |_window, cx| {
                    let (title, meta) = branch_widget_tooltip_text(
                        tooltip_kind,
                        branch_tooltip_name.as_deref(),
                        root_name.as_deref(),
                        incoming_outgoing.as_deref(),
                    );
                    match meta {
                        Some(meta) => {
                            Tooltip::with_meta(title, Some(&zed_actions::git::Branch), meta, cx)
                        }
                        None => Tooltip::for_action(title, &zed_actions::git::Branch, cx),
                    }
                });

                PopoverMenu::new("branch-menu")
                    .menu(move |window, cx| {
                        git_ui_core::build_branch_picker(
                            workspace.downgrade(),
                            effective_repository.clone(),
                            window,
                            cx,
                        )
                    })
                    .trigger(trigger)
                    .anchor(gpui::Anchor::TopRight)
            })
        });

        if worktree_button.is_none() && branch_picker.is_none() {
            return None;
        }

        let show_separator = worktree_button.is_some() && branch_picker.is_some();

        Some(
            h_flex()
                .debug_selector(|| WORKTREE_AND_BRANCH_DEBUG_SELECTOR.into())
                .min_w_0()
                .gap_1()
                .children(worktree_button.map(|button| div().min_w_0().child(button)))
                .when(show_separator, |this| {
                    this.child(
                        Label::new("/")
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .alpha(0.25),
                    )
                })
                .children(branch_picker.map(|picker| div().min_w_0().child(picker)))
                .into_any_element(),
        )
    }
}

/// Like `ProjectToolbarWidgetAction`, a project tab's tooltip is the project folder relative to
/// the home folder.
fn project_widget_tooltip(
    project_name: &SharedString,
    project_path: Option<&Path>,
) -> SharedString {
    project_path
        .map(|path| SharedString::from(path.compact().to_string_lossy().into_owned()))
        .unwrap_or_else(|| project_name.clone())
}

/// Updates the window's projects once the current event is handled: a project tab lives in the
/// title bar of one of those projects, which the update may switch away from or close.
fn update_multi_workspace_later(
    multi_workspace: WeakEntity<MultiWorkspace>,
    window: &mut Window,
    cx: &mut App,
    update: impl FnOnce(&mut MultiWorkspace, &mut Window, &mut Context<MultiWorkspace>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        multi_workspace
            .update(cx, |multi_workspace, cx| {
                update(multi_workspace, window, cx)
            })
            .log_err();
    });
}

fn close_project_tab(
    multi_workspace: WeakEntity<MultiWorkspace>,
    workspace: Entity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) {
    update_multi_workspace_later(
        multi_workspace,
        window,
        cx,
        move |multi_workspace, window, cx| {
            multi_workspace
                .close_workspace(&workspace, window, cx)
                .detach_and_log_err(cx);
        },
    );
}

/// Whether a separator follows each project tab: only between two tabs that are neither
/// active, hovered nor showing their menu, and never after the last one.
fn project_tab_separators(highlighted: &[bool]) -> Vec<bool> {
    highlighted
        .iter()
        .zip(highlighted.iter().skip(1))
        .map(|(tab, next_tab)| !tab && !next_tab)
        .chain((!highlighted.is_empty()).then_some(false))
        .collect()
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(MAX_SHORT_SHA_LENGTH).collect()
}

/// The branch icon when it shows the working tree status: conflicts win over modifications,
/// which win over additions, which win over deletions.
fn branch_status_icon(status: GitSummary, clean_color: Color) -> (IconName, Color) {
    let tracked = status.index + status.worktree;
    if status.conflict > 0 {
        (IconName::Warning, Color::VersionControlConflict)
    } else if tracked.modified > 0 {
        (IconName::SquareDot, Color::VersionControlModified)
    } else if tracked.added > 0 || status.untracked > 0 {
        (IconName::SquarePlus, Color::VersionControlAdded)
    } else if tracked.deleted > 0 {
        (IconName::SquareMinus, Color::VersionControlDeleted)
    } else {
        (IconName::GitBranch, clean_color)
    }
}

/// The worktree widget's text: the worktree, or the one being created or switched to.
fn worktree_display_label(
    worktree_label: &SharedString,
    creation_in_progress: Option<&SharedString>,
    is_switch: bool,
) -> SharedString {
    match creation_in_progress {
        Some(name) if is_switch => format!("Loading {name}…").into(),
        Some(name) => format!("Creating {name}…").into(),
        None => worktree_label.clone(),
    }
}

/// The branch widget tooltip's title and the lines under it.
fn branch_widget_tooltip_text(
    tooltip: BranchWidgetTooltip,
    branch_name: Option<&str>,
    root_name: Option<&str>,
    incoming_outgoing: Option<&str>,
) -> (SharedString, Option<String>) {
    match (tooltip, branch_name) {
        (BranchWidgetTooltip::DetachedHead, _) | (_, None) => {
            (SharedString::new_static(DETACHED_HEAD_TOOLTIP), None)
        }
        (BranchWidgetTooltip::RebaseInProgress, _) => {
            (SharedString::new_static(REBASE_IN_PROGRESS_TOOLTIP), None)
        }
        (BranchWidgetTooltip::Branch, Some(branch)) => (
            branch_widget_tooltip_title(branch).into(),
            branch_widget_tooltip_meta(root_name, incoming_outgoing),
        ),
    }
}

/// IntelliJ's VCS widget tooltip title (`tooltip.branch.widget.vcs.branch.name.text`).
fn branch_widget_tooltip_title(branch_name: &str) -> String {
    format!("Git Branch: {branch_name}")
}

/// The lines under the title of IntelliJ's VCS widget tooltip: the repository root when the
/// project has several (`tooltip.branch.widget.root.name.text`), then the incoming and outgoing
/// commits.
fn branch_widget_tooltip_meta(
    root_name: Option<&str>,
    incoming_outgoing: Option<&str>,
) -> Option<String> {
    let lines: Vec<String> = root_name
        .map(|root_name| format!("Root: {root_name}"))
        .into_iter()
        .chain(incoming_outgoing.map(str::to_string))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The incoming and outgoing line of IntelliJ's VCS widget tooltip
/// (`GitInOutCountersInProject.calcTooltip` for one repository).
fn incoming_outgoing_tooltip(incoming: u32, outgoing: u32) -> Option<String> {
    let commits = |count: u32| if count == 1 { "commit" } else { "commits" };
    match (incoming, outgoing) {
        (0, 0) => None,
        (incoming, 0) => Some(format!("{incoming} incoming {}", commits(incoming))),
        (0, outgoing) => Some(format!("{outgoing} outgoing {}", commits(outgoing))),
        (incoming, outgoing) => Some(format!(
            "{incoming} incoming and {outgoing} outgoing commits"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git::repository::{UpstreamTracking, UpstreamTrackingStatus};
    use gpui::{
        Background, Bounds, EventEmitter, FocusHandle, Modifiers, Quad, ScaledPixels,
        TestAppContext, UpdateGlobal as _, VisualTestContext, point, size,
    };
    use settings::{SettingsContent, SettingsStore};
    use std::{cell::RefCell, path::PathBuf, rc::Rc};
    use ui::ToolbarWidgetColors;
    use util::paths::PathStyle;
    use workspace::{AgentActivity, AppState};

    const PROJECT_ROOT: &str = "/flint";
    const DETACHED_HEAD_SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const LONG_BRANCH: &str = "feature/a-long-branch-name-that-cannot-fit-beside-the-tabs";
    const LONG_BRANCH_WIDGET: &str =
        "TOOLBAR_WIDGET-feature/a-long-branch-name-that-cannot-fit-beside-the-tabs";
    const BRANCH_PICKER_DEBUG_SELECTOR: &str = "title_bar_branch_picker_probe";

    struct TestRepository {
        branch: Option<&'static str>,
        upstream: Option<UpstreamTrackingStatus>,
        head_sha: Option<&'static str>,
    }

    async fn open_project_title_bar<'a>(
        cx: &'a mut TestAppContext,
        checked_out_branch: Option<&'static str>,
    ) -> (
        Entity<Workspace>,
        Entity<TitleBar>,
        &'a mut VisualTestContext,
    ) {
        open_project_title_bar_with_upstream(cx, checked_out_branch, None).await
    }

    async fn open_project_title_bar_with_upstream<'a>(
        cx: &'a mut TestAppContext,
        checked_out_branch: Option<&'static str>,
        upstream: Option<UpstreamTrackingStatus>,
    ) -> (
        Entity<Workspace>,
        Entity<TitleBar>,
        &'a mut VisualTestContext,
    ) {
        let repository = checked_out_branch.map(|branch| TestRepository {
            branch: Some(branch),
            upstream,
            head_sha: None,
        });
        open_project_title_bar_with_repository(cx, repository).await
    }

    async fn open_project_title_bar_with_repository(
        cx: &mut TestAppContext,
        repository: Option<TestRepository>,
    ) -> (Entity<Workspace>, Entity<TitleBar>, &mut VisualTestContext) {
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            PlatformTitleBar::init(cx);
            app_state
        });
        app_state
            .fs
            .create_dir(Path::new(PROJECT_ROOT))
            .await
            .expect("project root should be created");
        if let Some(repository) = repository {
            let dot_git = Path::new(PROJECT_ROOT).join(".git");
            app_state
                .fs
                .create_dir(&dot_git)
                .await
                .expect("git directory should be created");
            let fake_fs = app_state.fs.as_fake();
            if let Some(branch) = repository.branch {
                fake_fs.set_branch_name(&dot_git, Some(branch));
                if let Some(tracking) = repository.upstream {
                    fake_fs.set_upstream_for_repo(
                        &dot_git,
                        branch,
                        "origin/main",
                        UpstreamTracking::Tracked(tracking),
                    );
                }
            }
            if let Some(head_sha) = repository.head_sha {
                fake_fs.set_head_for_repo(&dot_git, &[], head_sha);
            }
        }
        let project = Project::test(app_state.fs.clone(), [Path::new(PROJECT_ROOT)], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace =
            multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
        let title_bar = workspace.update_in(cx, |workspace, window, cx| {
            let title_bar = cx.new(|cx| TitleBar::new("title-bar", workspace, None, window, cx));
            workspace.set_titlebar_item(title_bar.clone().into(), window, cx);
            title_bar
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (workspace, title_bar, cx)
    }

    fn update_user_settings(cx: &mut VisualTestContext, update: impl FnOnce(&mut SettingsContent)) {
        cx.update(|window, cx| {
            SettingsStore::update_global(cx, |store, cx| store.update_user_settings(cx, update));
            window.refresh();
        });
        cx.run_until_parked();
    }

    async fn add_repository_to_window(
        workspace: &Entity<Workspace>,
        root: &'static str,
        branch: &str,
        cx: &mut VisualTestContext,
    ) -> Entity<Workspace> {
        let fs = workspace.read_with(cx, |workspace, _| workspace.app_state().fs.clone());
        let dot_git = Path::new(root).join(".git");
        fs.create_dir(&dot_git)
            .await
            .expect("git directory should be created");
        fs.as_fake().set_branch_name(&dot_git, Some(branch));
        add_project_to_window(workspace, root, cx).await
    }

    #[gpui::test]
    async fn only_a_worktree_that_takes_long_is_named_while_it_is_created(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        update_user_settings(cx, |settings| {
            settings
                .title_bar
                .get_or_insert_default()
                .show_worktree_name = Some(true);
        });
        let widget = |cx: &mut VisualTestContext| {
            cx.debug_bounds(WORKTREE_AND_BRANCH_DEBUG_SELECTOR)
                .expect("the worktree widget is rendered")
        };
        let set_creation = |label: Option<&'static str>, cx: &mut VisualTestContext| {
            workspace.update(cx, |workspace, cx| {
                workspace.set_active_worktree_creation(label.map(SharedString::from), false, cx)
            });
            cx.run_until_parked();
        };
        let at_rest = widget(cx);

        set_creation(Some("a-worktree-with-a-long-name"), cx);
        assert_eq!(widget(cx), at_rest);
        set_creation(None, cx);
        cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
        cx.run_until_parked();
        assert_eq!(widget(cx), at_rest);

        set_creation(Some("a-worktree-with-a-long-name"), cx);
        cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
        cx.run_until_parked();
        assert!(widget(cx).size.width > at_rest.size.width);
        set_creation(None, cx);
        assert_eq!(widget(cx), at_rest);
    }

    fn activate_project(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
        let multi_workspace = multi_workspace_of(workspace, cx);
        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.activate(workspace.clone(), None, window, cx);
        });
        cx.run_until_parked();
    }

    struct BranchPickerProbe {
        focus_handle: FocusHandle,
    }

    impl EventEmitter<DismissEvent> for BranchPickerProbe {}

    impl Focusable for BranchPickerProbe {
        fn focus_handle(&self, _cx: &App) -> FocusHandle {
            self.focus_handle.clone()
        }
    }

    impl Render for BranchPickerProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .debug_selector(|| BRANCH_PICKER_DEBUG_SELECTOR.into())
                .track_focus(&self.focus_handle)
                .w(px(420.))
                .h(px(120.))
                .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
        }
    }

    fn install_branch_picker_probe(cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            git_ui_core::set_branch_picker_builder(
                |_, _, _, cx| {
                    let probe = cx.new(|cx| BranchPickerProbe {
                        focus_handle: cx.focus_handle(),
                    });
                    cx.new(|cx| git_ui_core::GitPickerPopover::new(probe, cx))
                },
                cx,
            );
        });
    }

    fn multi_workspace_of(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> Entity<MultiWorkspace> {
        workspace.read_with(cx, |workspace, _| {
            workspace
                .multi_workspace()
                .and_then(|multi_workspace| multi_workspace.upgrade())
                .expect("the workspace belongs to a window")
        })
    }

    /// Opens another project in the window, with its own title bar like `title_bar::init`
    /// gives every workspace, and makes it the active one.
    async fn add_project_to_window(
        workspace: &Entity<Workspace>,
        root: &'static str,
        cx: &mut VisualTestContext,
    ) -> Entity<Workspace> {
        let fs = workspace.read_with(cx, |workspace, _| workspace.app_state().fs.clone());
        fs.create_dir(Path::new(root))
            .await
            .expect("project root should be created");
        let project = Project::test(fs, [Path::new(root)], cx).await;
        let multi_workspace = multi_workspace_of(workspace, cx);
        let new_workspace = multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.test_add_workspace(project, window, cx)
        });
        new_workspace.update_in(cx, |workspace, window, cx| {
            let title_bar = cx.new(|cx| TitleBar::new("title-bar", workspace, None, window, cx));
            workspace.set_titlebar_item(title_bar.into(), window, cx);
        });
        cx.run_until_parked();
        new_workspace
    }

    fn project_tab_bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is rendered in the title bar"))
    }

    fn draw_title_bar(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    fn fills_inside(cx: &mut VisualTestContext, bounds: Bounds<Pixels>) -> Vec<Background> {
        quads_inside(cx, bounds)
            .into_iter()
            .map(|quad| quad.background)
            .collect()
    }

    fn projects_of_window(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> (Vec<Entity<Workspace>>, Entity<Workspace>) {
        let multi_workspace = multi_workspace_of(workspace, cx);
        multi_workspace.read_with(cx, |multi_workspace, _| {
            (
                multi_workspace.workspaces().cloned().collect(),
                multi_workspace.workspace().clone(),
            )
        })
    }

    #[gpui::test]
    async fn project_tabs_show_every_project_in_order_and_select_the_active_one(
        cx: &mut TestAppContext,
    ) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        add_project_to_window(&workspace, "/zed", cx).await;
        add_project_to_window(&workspace, "/notes", cx).await;

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        let notes_tab = project_tab_bounds(cx, "PROJECT_TAB-notes");
        assert!(
            flint_tab.right() <= zed_tab.left() && zed_tab.right() <= notes_tab.left(),
            "one tab per project, in the order the projects joined the window: {flint_tab:?}, {zed_tab:?}, {notes_tab:?}"
        );

        let (selected_fill, hover_fill, widget_height) = cx.update(|_, cx| {
            (
                Background::from(
                    cx.theme()
                        .colors()
                        .elevated_surface_background
                        .opacity(ui::GLASS_TINT),
                ),
                Background::from(ToolbarWidgetColors::on_frame(cx).hover),
                ui::utils::title_bar_widget_height(cx),
            )
        });
        assert!(
            fills_inside(cx, notes_tab).contains(&selected_fill),
            "the active project's tab sits on a glass control"
        );
        for tab in [flint_tab, zed_tab] {
            assert_eq!(
                fills_inside(cx, tab),
                Vec::new(),
                "the other tabs paint no fill at rest: {tab:?}"
            );
        }
        cx.simulate_mouse_move(zed_tab.center(), None, Modifiers::none());
        cx.run_until_parked();
        assert!(
            fills_inside(cx, zed_tab).contains(&hover_fill),
            "a hovered unselected tab takes the hover fill of controls on the frame"
        );
        cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            project_tab_bounds(cx, PROJECT_TABS_DEBUG_SELECTOR)
                .size
                .height,
            widget_height,
            "the tabs are as tall as the main toolbar widgets, like IntelliJ's 30 px window tabs"
        );
    }

    #[gpui::test]
    async fn a_single_project_still_shows_its_name_in_a_project_tab(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        let search_field = project_tab_bounds(cx, SEARCH_FIELD_DEBUG_SELECTOR);
        assert!(
            search_field.right() <= flint_tab.left(),
            "the project tab follows Search Everywhere: {search_field:?}, {flint_tab:?}"
        );
    }

    #[gpui::test]
    async fn clicking_a_project_tab_switches_to_its_project(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let zed = add_project_to_window(&workspace, "/zed", cx).await;
        assert_eq!(projects_of_window(&workspace, cx).1, zed);

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        cx.simulate_click(flint_tab.center(), Modifiers::none());
        cx.run_until_parked();

        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(active, workspace, "clicking a tab activates its project");
        assert_eq!(projects.len(), 2, "switching keeps every project open");
        assert!(
            cx.debug_bounds("PROJECT_TAB-zed").is_some(),
            "the newly active project's title bar shows the same tabs"
        );
    }

    #[gpui::test]
    async fn project_tab_includes_activity_from_secondary_worktrees(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let (fs, project) = workspace.read_with(cx, |workspace, _| {
            (
                workspace.app_state().fs.clone(),
                workspace.project().clone(),
            )
        });
        let root = Path::new("/worktrees/feature");
        fs.create_dir(root).await.expect("create secondary root");
        project
            .update(cx, |project, cx| {
                project.find_or_create_worktree(root, true, cx)
            })
            .await
            .expect("add secondary worktree");
        cx.run_until_parked();

        cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                let primary = activity.register_session(PathBuf::from(PROJECT_ROOT));
                activity.session_turn_finished(primary);
                let secondary = activity.register_session(root.join("src"));
                activity.session_working(secondary);
            });
        });
        draw_title_bar(cx);
        let indicator = project_tab_bounds(cx, "PROJECT_TAB_SNAKE-flint");
        assert!(
            quads_inside(cx, indicator).len() >= 5,
            "the running indicator paints its dots"
        );
        assert_eq!(cx.debug_bounds("PROJECT_TAB_COMPLETED-flint"), None);
    }

    #[gpui::test]
    async fn project_tabs_show_agent_activity_for_folder_and_worktree_projects(
        cx: &mut TestAppContext,
    ) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        add_project_to_window(&workspace, "/zed", cx).await;
        add_project_to_window(&workspace, "/worktrees/feature/trees", cx).await;
        let multi_workspace = multi_workspace_of(&workspace, cx);
        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.activate(workspace.clone(), None, window, cx);
        });
        cx.run_until_parked();

        let (zed_session, trees_session) = cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                let zed_session = activity.register_session(PathBuf::from("/zed/src/main.rs"));
                let trees_session = activity.register_session(PathBuf::from(
                    "/worktrees/feature/trees/packages/web/src/app.rs",
                ));
                activity.session_working(zed_session);
                activity.session_working(trees_session);
                (zed_session, trees_session)
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_SNAKE-zed").is_some(),
            "a running session in the folder project shows the snake"
        );
        assert!(
            cx.debug_bounds("PROJECT_TAB_SNAKE-trees").is_some(),
            "a running session nested in the worktree project shows the snake"
        );
        assert_eq!(
            cx.debug_bounds("PROJECT_TAB_SNAKE-flint"),
            None,
            "a project without a session shows no activity"
        );

        cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_turn_finished(zed_session);
                activity.session_idle(trees_session);
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-zed").is_some(),
            "a finished turn in the folder project shows completion"
        );
        assert!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-trees").is_some(),
            "a working session that went idle in the worktree project shows completion"
        );
        assert_eq!(cx.debug_bounds("PROJECT_TAB_SNAKE-zed"), None);
        assert_eq!(cx.debug_bounds("PROJECT_TAB_SNAKE-trees"), None);

        let flint_session = cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                let session = activity.register_session(PathBuf::from("/flint/notes.md"));
                activity.session_working(session);
                activity.session_turn_finished(session);
                session
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-flint").is_some(),
            "the completed session in /flint shows completion"
        );

        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        cx.simulate_click(zed_tab.center(), Modifiers::none());
        cx.run_until_parked();
        draw_title_bar(cx);
        assert_eq!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-zed"),
            None,
            "clicking the zed tab clears its completion indicator"
        );
        assert!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-trees").is_some(),
            "clicking zed leaves the trees completion indicator"
        );
        assert!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-flint").is_some(),
            "clicking zed leaves the flint completion indicator"
        );

        cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_working(zed_session);
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_SNAKE-zed").is_some(),
            "resuming work restarts the snake on the zed tab"
        );
        assert_eq!(cx.debug_bounds("PROJECT_TAB_COMPLETED-zed"), None);

        cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_idle(zed_session);
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-zed").is_some(),
            "going idle again shows completion on the zed tab"
        );
        assert_eq!(cx.debug_bounds("PROJECT_TAB_SNAKE-zed"), None);

        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        cx.simulate_click(zed_tab.center(), Modifiers::none());
        cx.run_until_parked();
        draw_title_bar(cx);
        assert_eq!(
            cx.debug_bounds("PROJECT_TAB_COMPLETED-zed"),
            None,
            "clicking the already active zed tab also clears its completion indicator"
        );

        cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_needs_approval(flint_session);
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_ATTENTION-flint").is_some(),
            "an approval request shows attention on the flint tab"
        );
        assert_eq!(cx.debug_bounds("PROJECT_TAB_COMPLETED-flint"), None);

        cx.update(|_, cx| {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_failed(flint_session);
            })
        });
        draw_title_bar(cx);
        assert!(
            cx.debug_bounds("PROJECT_TAB_FAILED-flint").is_some(),
            "a failed session shows failure on the flint tab"
        );
        assert_eq!(cx.debug_bounds("PROJECT_TAB_ATTENTION-flint"), None);
    }

    #[gpui::test]
    async fn project_tabs_follow_the_search_field_and_share_the_free_width(
        cx: &mut TestAppContext,
    ) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        add_project_to_window(&workspace, "/zed", cx).await;
        let multi_workspace = multi_workspace_of(&workspace, cx);
        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.activate(workspace.clone(), None, window, cx);
        });
        cx.run_until_parked();

        let search_field = project_tab_bounds(cx, SEARCH_FIELD_DEBUG_SELECTOR);
        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        assert!(
            search_field.right() + PROJECT_TABS_GAP <= flint_tab.left()
                && flint_tab.right() <= zed_tab.left(),
            "the tabs come right after Search Everywhere: {search_field:?}, {flint_tab:?}, {zed_tab:?}"
        );
        for tab in [flint_tab, zed_tab] {
            assert_eq!(
                tab.size.width,
                PROJECT_TAB_MAX_WIDTH - PROJECT_TAB_FILL_INSET * 2.,
                "with room to spare every tab gets its full width, not just its title: {tab:?}"
            );
            assert_eq!(
                tab.size.height,
                cx.update(|_, cx| ui::utils::title_bar_widget_height(cx))
            );
        }

        for root in [
            "/a-project-with-a-really-long-folder-name-number-one",
            "/a-project-with-a-really-long-folder-name-number-two",
            "/a-project-with-a-really-long-folder-name-number-three",
            "/a-project-with-a-really-long-folder-name-number-four",
            "/a-project-with-a-really-long-folder-name-number-five",
            "/a-project-with-a-really-long-folder-name-number-six",
            "/a-project-with-a-really-long-folder-name-number-seven",
            "/a-project-with-a-really-long-folder-name-number-eight",
        ] {
            add_project_to_window(&workspace, root, cx).await;
        }
        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.activate(workspace.clone(), None, window, cx);
        });
        cx.run_until_parked();

        let title_bar_height = cx.update(|window, cx| platform_title_bar_height(window, cx));
        let viewport_width = cx.update(|window, _| window.viewport_size().width);
        let branch_widget = project_tab_bounds(cx, WORKTREE_AND_BRANCH_DEBUG_SELECTOR);
        let search_field = project_tab_bounds(cx, SEARCH_FIELD_DEBUG_SELECTOR);
        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        assert!(
            search_field.right() <= flint_tab.left() && flint_tab.right() <= branch_widget.left(),
            "many projects keep the order: {search_field:?}, {flint_tab:?}, {branch_widget:?}"
        );
        assert_visible_inside_title_bar(search_field, title_bar_height, "Search Everywhere field");
        assert!(
            search_field.right() <= viewport_width,
            "many projects never push the search field out of the window: {search_field:?}"
        );
        assert!(
            search_field.size.width >= px(200.),
            "the search field keeps its width while the tabs shrink: {search_field:?}"
        );
        assert!(
            flint_tab.size.width < PROJECT_TAB_MAX_WIDTH - PROJECT_TAB_FILL_INSET * 2.
                && flint_tab.size.width >= PROJECT_TAB_MIN_WIDTH - PROJECT_TAB_FILL_INSET * 2.,
            "many tabs share the row equally down to a readable width: {flint_tab:?}"
        );
    }

    #[gpui::test]
    async fn the_close_button_and_a_middle_click_close_only_that_project(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let zed = add_project_to_window(&workspace, "/zed", cx).await;
        let notes = add_project_to_window(&workspace, "/notes", cx).await;

        assert_eq!(
            cx.debug_bounds("PROJECT_TAB_CLOSE-zed"),
            None,
            "the close button shows only on hover"
        );
        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        cx.simulate_mouse_move(zed_tab.center(), None, Modifiers::none());
        cx.run_until_parked();
        let close_button = project_tab_bounds(cx, "PROJECT_TAB_CLOSE-zed");
        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        let zed_label = project_tab_bounds(cx, "PROJECT_TAB_LABEL-zed");
        assert!(
            close_button.right() <= zed_tab.center().x,
            "the close button sits on the left of the tab, like IntelliJ's window tabs"
        );
        assert!(
            zed_label.left() - close_button.right() >= PROJECT_TAB_CLOSE_GAP,
            "the title keeps clear of the close button: {close_button:?}, {zed_label:?}"
        );
        assert!(
            close_button.size.width >= PROJECT_TAB_CLOSE_SLOT
                && close_button.size.height >= PROJECT_TAB_CLOSE_SLOT,
            "the close button is an easy target: {close_button:?}"
        );
        assert!(
            (zed_label.center().x - zed_tab.center().x).abs() <= px(1.),
            "the title is centered in the tab: {zed_tab:?}, {zed_label:?}"
        );

        cx.simulate_click(close_button.center(), Modifiers::none());
        cx.run_until_parked();
        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(
            projects,
            vec![workspace.clone(), notes.clone()],
            "the close button closes only its project"
        );
        assert_eq!(
            active, notes,
            "closing another tab keeps the active project"
        );
        assert!(!projects.contains(&zed));

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        cx.simulate_mouse_down(flint_tab.center(), MouseButton::Middle, Modifiers::none());
        cx.simulate_mouse_up(flint_tab.center(), MouseButton::Middle, Modifiers::none());
        cx.run_until_parked();
        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(
            projects,
            vec![notes.clone()],
            "a middle click closes the tab"
        );
        assert_eq!(active, notes);
    }

    #[gpui::test]
    async fn the_project_tab_menu_offers_intellij_tab_actions(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let zed = add_project_to_window(&workspace, "/zed", cx).await;
        add_project_to_window(&workspace, "/notes", cx).await;

        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        cx.simulate_mouse_down(zed_tab.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(zed_tab.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        for item in [
            "MENU_ITEM-Close Tab",
            "MENU_ITEM-Close Other Tabs",
            "MENU_ITEM-Move Tab to New Window",
        ] {
            assert!(
                cx.debug_bounds(item).is_some(),
                "the tab menu offers {item}"
            );
        }

        let close_others = project_tab_bounds(cx, "MENU_ITEM-Close Other Tabs");
        cx.simulate_click(close_others.center(), Modifiers::none());
        cx.run_until_parked();
        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(
            projects,
            vec![zed.clone()],
            "Close Other Tabs keeps only that project"
        );
        assert_eq!(active, zed);
    }

    #[gpui::test]
    async fn a_single_project_tab_cannot_be_moved_to_a_new_window(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        cx.simulate_mouse_down(flint_tab.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(flint_tab.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        let move_tab = project_tab_bounds(cx, "MENU_ITEM-Move Tab to New Window");
        cx.simulate_click(move_tab.center(), Modifiers::none());
        cx.run_until_parked();

        let multi_workspace = multi_workspace_of(&workspace, cx);
        multi_workspace
            .update_in(cx, |multi_workspace, window, cx| {
                multi_workspace.move_workspace_to_new_window(&workspace, window, cx)
            })
            .await
            .expect("moving the only tab is a no-op");
        cx.run_until_parked();

        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(projects, vec![workspace.clone()]);
        assert_eq!(active, workspace);
        assert_eq!(
            cx.update(|_, cx| cx.windows().len()),
            1,
            "the only project stays in its window instead of leaving an empty one behind"
        );
    }

    #[gpui::test]
    async fn switching_projects_clears_the_hover_of_a_tab_clicked_in_another_title_bar(
        cx: &mut TestAppContext,
    ) {
        let (workspace, title_bar, cx) = open_project_title_bar(cx, None).await;
        let zed = add_project_to_window(&workspace, "/zed", cx).await;
        let multi_workspace = multi_workspace_of(&workspace, cx);
        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.activate(workspace.clone(), None, window, cx);
        });
        cx.run_until_parked();

        let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
        cx.simulate_mouse_move(zed_tab.center(), None, Modifiers::none());
        cx.run_until_parked();
        cx.simulate_click(zed_tab.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(projects_of_window(&workspace, cx).1, zed);
        cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
        cx.run_until_parked();

        multi_workspace.update_in(cx, |multi_workspace, window, cx| {
            multi_workspace.activate(workspace.clone(), None, window, cx);
        });
        cx.run_until_parked();

        assert_eq!(
            title_bar.read_with(cx, |title_bar, _| title_bar.hovered_project_tab),
            None,
            "the tab clicked before the switch is not drawn hovered"
        );
        assert_eq!(
            cx.debug_bounds("PROJECT_TAB_CLOSE-zed"),
            None,
            "and shows no close button"
        );
    }

    #[gpui::test]
    async fn move_tab_to_new_window_moves_only_that_project(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let zed = add_project_to_window(&workspace, "/zed", cx).await;

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        cx.simulate_mouse_down(flint_tab.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(flint_tab.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        let move_tab = project_tab_bounds(cx, "MENU_ITEM-Move Tab to New Window");
        cx.simulate_click(move_tab.center(), Modifiers::none());
        cx.run_until_parked();

        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(
            projects,
            vec![zed.clone()],
            "the moved project leaves this window"
        );
        assert_eq!(active, zed);
        assert_eq!(
            cx.update(|_, cx| cx.windows().len()),
            2,
            "the moved project opens in a window of its own"
        );
    }

    #[gpui::test]
    async fn dragging_a_project_tab_onto_another_moves_it_there(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let zed = add_project_to_window(&workspace, "/zed", cx).await;
        let notes = add_project_to_window(&workspace, "/notes", cx).await;

        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        let notes_tab = project_tab_bounds(cx, "PROJECT_TAB-notes");
        cx.simulate_mouse_down(flint_tab.center(), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            flint_tab.center() + point(px(20.), px(0.)),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        cx.simulate_mouse_move(
            notes_tab.center(),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        cx.simulate_mouse_up(notes_tab.center(), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();

        let (projects, active) = projects_of_window(&workspace, cx);
        assert_eq!(
            projects,
            vec![zed, notes.clone(), workspace.clone()],
            "the dragged tab takes the place of the tab it is dropped on"
        );
        assert_eq!(active, notes, "dragging a tab does not switch projects");
        let notes_tab = project_tab_bounds(cx, "PROJECT_TAB-notes");
        let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
        assert!(notes_tab.right() <= flint_tab.left());
    }

    #[gpui::test]
    async fn project_tabs_tell_projects_with_the_same_name_apart(cx: &mut TestAppContext) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        add_project_to_window(&workspace, "/worktrees/feature/flint", cx).await;

        assert!(
            cx.debug_bounds("PROJECT_TAB-flint [/flint]").is_some(),
            "a project that shares its name gets its folder in brackets, like IntelliJ's frame title"
        );
        assert!(cx.debug_bounds("PROJECT_TAB-flint [feature]").is_some());
        assert_eq!(cx.debug_bounds("PROJECT_TAB-flint"), None);
    }

    #[gpui::test]
    async fn inactive_window_dims_title_bar_controls(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let selected_fill = cx.update(|_, cx| {
            Background::from(
                cx.theme()
                    .colors()
                    .elevated_surface_background
                    .opacity(ui::GLASS_TINT),
            )
        });
        let inactive_opacity = ui::frame_content_opacity(false);
        let project_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");

        assert!(cx.update(|window, _| window.is_window_active()));
        assert!(
            fills_inside(cx, project_tab).contains(&selected_fill),
            "an active window paints the selected project tab at full strength"
        );

        cx.deactivate_window();
        cx.run_until_parked();

        assert!(!cx.update(|window, _| window.is_window_active()));
        let inactive_tab_fills = fills_inside(cx, project_tab);
        assert!(
            inactive_tab_fills.contains(&selected_fill.opacity(inactive_opacity)),
            "an inactive window dims the selected project tab"
        );
        assert!(
            !inactive_tab_fills.contains(&selected_fill),
            "no undimmed project tab remains in an inactive window"
        );
    }

    #[gpui::test]
    async fn the_branch_widget_ends_the_title_bar_after_the_search_field_and_tabs(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        let title_bar_height = cx.update(|window, cx| platform_title_bar_height(window, cx));
        let viewport_width = cx.update(|window, _| window.viewport_size().width);
        let project_tabs = cx
            .debug_bounds(PROJECT_TABS_DEBUG_SELECTOR)
            .expect("the project tabs are rendered in the title bar");
        let branch_widget = cx
            .debug_bounds(WORKTREE_AND_BRANCH_DEBUG_SELECTOR)
            .expect("a checked-out branch should show the branch picker");
        let search_field = cx
            .debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR)
            .expect("the Search Everywhere field is rendered in the title bar");
        let editor_island = cx
            .debug_bounds("center_island")
            .expect("the editor island is rendered");

        assert_visible_inside_title_bar(search_field, title_bar_height, "Search Everywhere field");
        assert!(
            search_field.right() <= project_tabs.left()
                && project_tabs.right() <= branch_widget.left(),
            "the title bar reads the search field, the project tabs, then the branch: {search_field:?}, {project_tabs:?}, {branch_widget:?}"
        );
        assert!(
            search_field.size.width >= px(200.),
            "the search field is a wide field, not an icon button: {search_field:?}"
        );
        assert!(
            search_field.right() < viewport_width / 2.,
            "the search field stays on the left: {search_field:?}"
        );
        assert!(
            (branch_widget.right() - editor_island.right()).abs() <= px(0.5),
            "the branch widget is level with the editor island: {branch_widget:?}, {editor_island:?}"
        );
        assert_eq!(
            search_field.size.height, project_tabs.size.height,
            "the search field is as tall as the project tabs and the branch widget"
        );
    }

    #[gpui::test]
    async fn switching_between_short_and_long_branch_names_moves_nothing_else(
        cx: &mut TestAppContext,
    ) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        let zed = add_repository_to_window(&workspace, "/zed", LONG_BRANCH, cx).await;
        let fixed_widgets = [
            SEARCH_FIELD_DEBUG_SELECTOR,
            "PROJECT_TAB-flint",
            "PROJECT_TAB-zed",
        ];
        let mut long_branch_widths = Vec::new();

        for window_width in [700., 1100., 2200.] {
            cx.simulate_resize(size(px(window_width), px(800.)));
            activate_project(&workspace, cx);
            let with_short_branch = fixed_widgets.map(|selector| project_tab_bounds(cx, selector));
            activate_project(&zed, cx);
            let with_long_branch = fixed_widgets.map(|selector| project_tab_bounds(cx, selector));
            assert_eq!(
                with_short_branch, with_long_branch,
                "the branch name moves or resizes nothing at {window_width} px"
            );

            let branch_widget = project_tab_bounds(cx, LONG_BRANCH_WIDGET);
            let editor_island = project_tab_bounds(cx, "center_island");
            let [_, flint_tab, zed_tab] = with_long_branch;
            assert!(
                (branch_widget.right() - editor_island.right()).abs() <= px(0.5),
                "the long branch is level with the editor island at {window_width} px: {branch_widget:?}, {editor_island:?}"
            );
            assert!(
                zed_tab.right() <= branch_widget.left(),
                "the long branch does not cover the tabs at {window_width} px: {zed_tab:?}, {branch_widget:?}"
            );
            for tab in [flint_tab, zed_tab] {
                assert!(
                    tab.size.width >= PROJECT_TAB_MIN_WIDTH - PROJECT_TAB_FILL_INSET * 2. - px(1.),
                    "the branch shrinks before the tabs do at {window_width} px: {tab:?}"
                );
            }
            long_branch_widths.push(branch_widget.size.width);
        }

        assert!(
            long_branch_widths[0] < long_branch_widths[1]
                && long_branch_widths[1] < long_branch_widths[2],
            "a narrower window cuts the long branch name shorter: {long_branch_widths:?}"
        );
    }

    #[gpui::test]
    async fn title_bar_controls_take_clicks_at_every_width_scale_and_font_size(
        cx: &mut TestAppContext,
    ) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        let zed = add_repository_to_window(&workspace, "/zed", LONG_BRANCH, cx).await;
        install_branch_picker_probe(cx);
        let search_requests = Rc::new(RefCell::new(0));
        workspace.update_in(cx, |workspace, _, cx| {
            let search_requests = search_requests.clone();
            workspace.register_action(
                move |_, _: &zed_actions::search_everywhere::Toggle, _, _| {
                    *search_requests.borrow_mut() += 1;
                },
            );
            cx.notify();
        });

        for window_width in [700., 1100., 2200.] {
            for scale_factor in [1., 1.5, 2.] {
                for ui_font_size in [12., 15., 20.] {
                    let description =
                        format!("{window_width} px, {scale_factor}x, {ui_font_size} px font");
                    update_user_settings(cx, |settings| {
                        settings.theme.ui_font_size = Some(ui_font_size.into());
                    });
                    cx.update(|window, cx| {
                        theme_settings::setup_ui_font(window, cx);
                    });
                    cx.simulate_scale_factor_change(scale_factor);
                    cx.simulate_resize(size(px(window_width), px(800.)));
                    activate_project(&workspace, cx);
                    workspace.update_in(cx, |workspace, window, cx| {
                        window.focus(&workspace.focus_handle(cx), cx);
                    });
                    cx.run_until_parked();

                    let requests_before = *search_requests.borrow();
                    let search_field = project_tab_bounds(cx, SEARCH_FIELD_DEBUG_SELECTOR);
                    cx.simulate_click(search_field.center(), Modifiers::none());
                    cx.run_until_parked();
                    assert_eq!(
                        *search_requests.borrow(),
                        requests_before + 1,
                        "the search field takes a click at {description}"
                    );

                    let branch_widget = project_tab_bounds(cx, "TOOLBAR_WIDGET-main");
                    cx.simulate_click(branch_widget.center(), Modifiers::none());
                    cx.run_until_parked();
                    let picker = cx
                        .debug_bounds(BRANCH_PICKER_DEBUG_SELECTOR)
                        .unwrap_or_else(|| panic!("the branch opens its popup at {description}"));
                    assert!(
                        picker.left() >= px(0.) && picker.right() <= px(window_width),
                        "the branch popup opens inside the window at {description}: {picker:?}"
                    );
                    cx.simulate_click(point(px(1.), px(700.)), Modifiers::none());
                    cx.run_until_parked();
                    assert_eq!(
                        cx.debug_bounds(BRANCH_PICKER_DEBUG_SELECTOR),
                        None,
                        "a click outside closes the branch popup at {description}"
                    );

                    let zed_tab = project_tab_bounds(cx, "PROJECT_TAB-zed");
                    cx.simulate_click(zed_tab.center(), Modifiers::none());
                    cx.run_until_parked();
                    assert_eq!(
                        projects_of_window(&workspace, cx).1,
                        zed,
                        "a project tab takes a click at {description}"
                    );
                    let flint_tab = project_tab_bounds(cx, "PROJECT_TAB-flint");
                    cx.simulate_click(flint_tab.center(), Modifiers::none());
                    cx.run_until_parked();
                    assert_eq!(
                        projects_of_window(&workspace, cx).1,
                        workspace,
                        "a project tab switches back at {description}"
                    );
                }
            }
        }
    }

    #[gpui::test]
    async fn branch_widget_follows_the_upstream_tracking_of_the_branch(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar_with_upstream(
            cx,
            Some("main"),
            Some(UpstreamTrackingStatus {
                ahead: 1,
                behind: 2,
            }),
        )
        .await;

        assert!(
            cx.debug_bounds("title_bar_incoming_commits").is_some(),
            "a branch behind its upstream draws the incoming arrow"
        );
        assert!(
            cx.debug_bounds("title_bar_outgoing_commits").is_some(),
            "a branch ahead of its upstream draws the outgoing arrow"
        );
    }

    #[gpui::test]
    async fn branch_widget_draws_no_arrows_for_a_branch_in_sync(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        assert_eq!(cx.debug_bounds("title_bar_incoming_commits"), None);
        assert_eq!(cx.debug_bounds("title_bar_outgoing_commits"), None);
    }

    fn assert_visible_inside_title_bar(
        widget: gpui::Bounds<Pixels>,
        title_bar_height: Pixels,
        label: &str,
    ) {
        assert!(
            widget.size.width > px(0.) && widget.size.height > px(0.),
            "the {label} is drawn with a visible size, got {widget:?}"
        );
        assert!(
            widget.top() >= px(0.) && widget.bottom() <= title_bar_height,
            "the {label} sits inside the {title_bar_height:?} title bar strip, got {widget:?}"
        );
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    async fn title_bar_widgets_stay_visible_beside_the_traffic_lights_outside_full_screen(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        let title_bar_height = cx.update(|window, cx| platform_title_bar_height(window, cx));
        let traffic_light_padding = px(ui::utils::TRAFFIC_LIGHT_PADDING);
        let widgets = |cx: &mut VisualTestContext, phase: &str| {
            [
                WORKTREE_AND_BRANCH_DEBUG_SELECTOR,
                SEARCH_FIELD_DEBUG_SELECTOR,
                PROJECT_TABS_DEBUG_SELECTOR,
            ]
            .map(|selector| {
                let bounds = cx
                    .debug_bounds(selector)
                    .unwrap_or_else(|| panic!("{phase} the {selector} is shown in the title bar"));
                assert_visible_inside_title_bar(
                    bounds,
                    title_bar_height,
                    &format!("{selector} {phase}"),
                );
                bounds
            })
        };

        assert!(
            !cx.update(|window, _| window.is_fullscreen()),
            "a new project window opens outside full screen"
        );
        let [_, search_field, _] = widgets(cx, "outside full screen");
        assert!(
            search_field.left() >= traffic_light_padding,
            "outside full screen the search field starts after the macOS window buttons, got {search_field:?}"
        );
        let windowed_search_field_left = search_field.left();

        cx.update(|window, _| {
            window.toggle_fullscreen();
            window.refresh();
        });
        cx.run_until_parked();

        assert!(
            cx.update(|window, _| window.is_fullscreen()),
            "toggling full screen puts the window in full screen"
        );
        let [branch_widget, search_field, project_tabs] = widgets(cx, "in full screen");
        assert!(
            search_field.left() < traffic_light_padding,
            "in full screen the search field moves into the space of the hidden macOS window buttons, got {search_field:?}"
        );
        assert!(
            search_field.left() < windowed_search_field_left,
            "in full screen the search field shifts left compared to windowed mode, got {search_field:?} (windowed {windowed_search_field_left:?})"
        );
        assert!(
            search_field.right() <= project_tabs.left()
                && project_tabs.right() <= branch_widget.left(),
            "in full screen the widgets keep their order: {search_field:?}, {project_tabs:?}, {branch_widget:?}"
        );

        cx.update(|window, _| {
            window.toggle_fullscreen();
            window.refresh();
        });
        cx.run_until_parked();

        assert!(
            !cx.update(|window, _| window.is_fullscreen()),
            "toggling full screen again returns the window to windowed mode"
        );
        let [_, search_field, _] = widgets(cx, "after leaving full screen");
        assert!(
            search_field.left() >= traffic_light_padding,
            "after leaving full screen the search field starts after the macOS window buttons again, got {search_field:?}"
        );
    }

    #[gpui::test]
    async fn clicking_the_search_field_opens_search_everywhere_on_its_default_tab(
        cx: &mut TestAppContext,
    ) {
        let (workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let requested_tabs = Rc::new(RefCell::new(Vec::new()));
        workspace.update_in(cx, |workspace, _, cx| {
            let requested_tabs = requested_tabs.clone();
            workspace.register_action(
                move |_, action: &zed_actions::search_everywhere::Toggle, _, _| {
                    requested_tabs.borrow_mut().push(action.tab);
                },
            );
            cx.notify();
        });
        cx.run_until_parked();

        let search_field = cx
            .debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR)
            .expect("the Search Everywhere field should be rendered in the title bar");
        cx.simulate_click(search_field.center(), Modifiers::none());
        cx.run_until_parked();

        assert_eq!(
            *requested_tabs.borrow(),
            vec![None],
            "one click opens Search Everywhere once, on its default tab"
        );
    }

    #[gpui::test]
    async fn show_search_button_false_removes_the_search_field(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        assert!(
            cx.debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR).is_some(),
            "the Search Everywhere field is shown by default"
        );

        update_user_settings(cx, |settings| {
            settings
                .title_bar
                .get_or_insert_default()
                .show_search_button = Some(false);
        });

        assert_eq!(
            cx.debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR),
            None,
            "turning off show_search_button removes the Search Everywhere field"
        );
        assert!(
            cx.debug_bounds(PROJECT_TABS_DEBUG_SELECTOR).is_some(),
            "the project tabs stay when the search field is hidden"
        );
    }

    #[gpui::test]
    async fn title_bar_has_no_navigation_search_or_settings_icon_buttons(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        for selector in [
            "ICON-ArrowLeft",
            "ICON-ArrowRight",
            "ICON-MagnifyingGlass",
            "ICON-Settings",
            "title_bar_search_button",
            "title_bar_settings_button",
            "title_bar_navigation_buttons",
        ] {
            assert_eq!(
                cx.debug_bounds(selector),
                None,
                "the title bar keeps only the project, branch and search widgets, but {selector} is rendered"
            );
        }
    }

    #[track_caller]
    fn assert_square(bounds: Bounds<Pixels>, expected: f32, label: &str) {
        for side in [bounds.size.width, bounds.size.height] {
            assert!(
                (f32::from(side) - expected).abs() < 0.01,
                "the {label} is {bounds:?}, expected {expected} px square"
            );
        }
    }

    #[track_caller]
    fn assert_covers(fill: Bounds<ScaledPixels>, control: Bounds<ScaledPixels>) {
        for (fill_edge, control_edge) in [
            (fill.left(), control.left()),
            (fill.top(), control.top()),
            (fill.right(), control.right()),
            (fill.bottom(), control.bottom()),
        ] {
            assert!(
                (fill_edge.0 - control_edge.0).abs() <= 1.,
                "the fill covers the whole control: {fill:?} in {control:?}"
            );
        }
    }

    fn quads_inside(cx: &mut VisualTestContext, bounds: Bounds<Pixels>) -> Vec<Quad> {
        let (scale_factor, quads) =
            cx.update(|window, _| (window.scale_factor(), window.painted_quads()));
        let bounds = bounds.scale(scale_factor);
        quads
            .into_iter()
            .filter(|quad| bounds.contains(&quad.bounds.center()))
            .collect()
    }

    #[gpui::test]
    async fn title_bar_icon_size_grows_the_search_field_with_the_other_widgets(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        let default_field = cx
            .debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR)
            .expect("the Search Everywhere field is rendered in the title bar");

        update_user_settings(cx, |settings| {
            settings.title_bar.get_or_insert_default().icon_size = Some(21);
        });

        let title_bar_height = cx.update(|window, cx| platform_title_bar_height(window, cx));
        let branch_widget = cx
            .debug_bounds(WORKTREE_AND_BRANCH_DEBUG_SELECTOR)
            .expect("the branch widget is rendered in the title bar");
        let scaled_field = cx
            .debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR)
            .expect("the Search Everywhere field is rendered in the title bar");
        assert_visible_inside_title_bar(scaled_field, title_bar_height, "scaled search field");
        assert_eq!(
            scaled_field.size.height, branch_widget.size.height,
            "the scaled search field stays as tall as the scaled widgets"
        );
        assert!(
            scaled_field.size.height > default_field.size.height
                && scaled_field.size.width > default_field.size.width,
            "a larger title_bar.icon_size grows the search field: {default_field:?} -> {scaled_field:?}"
        );
    }

    #[gpui::test]
    async fn title_bar_controls_fit_at_every_mac_scale_and_font_size(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;
        let configurations = [
            (13., 1., settings::UiDensity::Default),
            (15., 2., settings::UiDensity::Default),
            (20., 2., settings::UiDensity::Compact),
        ];
        for (ui_font_size, scale_factor, density) in configurations {
            update_user_settings(cx, |settings| {
                settings.theme.ui_font_size = Some(ui_font_size.into());
                settings.theme.ui_density = Some(density);
            });
            cx.update(|window, cx| {
                theme_settings::setup_ui_font(window, cx);
            });
            cx.simulate_scale_factor_change(scale_factor);
            cx.run_until_parked();
            let title_bar_height = cx.update(|window, cx| platform_title_bar_height(window, cx));
            let viewport_width = cx.update(|window, _| window.viewport_size().width);
            let description = format!("{ui_font_size} px, {scale_factor}x, {density:?}");
            for selector in [
                WORKTREE_AND_BRANCH_DEBUG_SELECTOR,
                SEARCH_FIELD_DEBUG_SELECTOR,
                PROJECT_TABS_DEBUG_SELECTOR,
            ] {
                let bounds = cx
                    .debug_bounds(selector)
                    .unwrap_or_else(|| panic!("{selector} is rendered at {description}"));
                assert_visible_inside_title_bar(
                    bounds,
                    title_bar_height,
                    &format!("{selector} at {description}"),
                );
                assert!(
                    bounds.left() >= px(0.) && bounds.right() <= viewport_width,
                    "{selector} stays inside the window at {description}: {bounds:?}"
                );
            }
        }
    }

    #[gpui::test]
    async fn project_tabs_keep_label_room_at_larger_icon_scales_and_font_sizes(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        let configurations = [
            (None, 16., 1.),
            (Some(21), 16., 1.),
            (Some(28), 16., 1.),
            (Some(21), 20., 1.),
            (Some(28), 20., 2.),
        ];
        for (icon_size, ui_font_size, scale_factor) in configurations {
            update_user_settings(cx, |settings| {
                settings.title_bar.get_or_insert_default().icon_size = icon_size;
                settings.theme.ui_font_size = Some(ui_font_size.into());
            });
            cx.update(|window, cx| {
                theme_settings::setup_ui_font(window, cx);
            });
            cx.simulate_scale_factor_change(scale_factor);
            cx.run_until_parked();

            let description = format!(
                "icon_size={icon_size:?}, ui_font_size={ui_font_size}, scale_factor={scale_factor}"
            );
            let tab = cx
                .debug_bounds("PROJECT_TAB-flint")
                .unwrap_or_else(|| panic!("project tab is rendered at {description}"));
            cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
            cx.run_until_parked();

            let tab = cx
                .debug_bounds("PROJECT_TAB-flint")
                .unwrap_or_else(|| panic!("project tab is rendered at {description}"));
            let label = cx
                .debug_bounds("PROJECT_TAB_LABEL-flint")
                .unwrap_or_else(|| panic!("project tab label is rendered at {description}"));
            let close_button = cx
                .debug_bounds("PROJECT_TAB_CLOSE-flint")
                .unwrap_or_else(|| panic!("project tab close button is rendered at {description}"));

            assert!(
                label.left() >= tab.left() && label.right() <= tab.right(),
                "project tab label stays inside the tab at {description}: tab={tab:?}, label={label:?}"
            );
            assert!(
                label.size.width > px(0.),
                "project tab label has room at {description}: {label:?}"
            );
            assert!(
                close_button.left() >= tab.left() && close_button.right() <= tab.right(),
                "close button stays inside the tab at {description}: tab={tab:?}, close={close_button:?}"
            );
            assert!(
                close_button.right() <= label.left(),
                "project tab label does not overlap the close button at {description}: close={close_button:?}, label={label:?}"
            );
            assert!(
                (label.center().x - tab.center().x).abs() <= px(2.),
                "project tab label stays centered at {description}: tab={tab:?}, label={label:?}"
            );
        }
    }

    #[gpui::test]
    async fn title_bar_height_never_cuts_off_the_toolbar_widgets(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        for density in [settings::UiDensity::Default, settings::UiDensity::Compact] {
            for configured_height in 24..=64 {
                update_user_settings(cx, |settings| {
                    settings.theme.ui_density = Some(density);
                    settings.title_bar.get_or_insert_default().height = Some(configured_height);
                });

                let title_bar_height =
                    cx.update(|window, cx| platform_title_bar_height(window, cx));
                let widget_height = cx.update(|_, cx| ui::utils::title_bar_widget_height(cx));
                assert_eq!(
                    title_bar_height,
                    px(configured_height as f32).max(widget_height),
                    "a title_bar.height below the controls is raised to them"
                );
                for selector in [
                    SEARCH_FIELD_DEBUG_SELECTOR,
                    PROJECT_TABS_DEBUG_SELECTOR,
                    WORKTREE_AND_BRANCH_DEBUG_SELECTOR,
                ] {
                    let widget = cx
                        .debug_bounds(selector)
                        .unwrap_or_else(|| panic!("{selector} is rendered in the title bar"));
                    assert_eq!(widget.size.height, widget_height);
                    assert_visible_inside_title_bar(
                        widget,
                        title_bar_height,
                        &format!("{selector} at {configured_height} px in {density:?} density"),
                    );
                }
            }
        }
    }

    #[gpui::test]
    async fn toolbar_widgets_are_combo_controls_on_glass_in_every_density(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        for (density, expected_height) in [
            (settings::UiDensity::Default, 30.),
            (settings::UiDensity::Compact, 26.),
        ] {
            update_user_settings(cx, |settings| {
                settings.theme.ui_density = Some(density);
            });
            for selector in [
                PROJECT_TABS_DEBUG_SELECTOR,
                WORKTREE_AND_BRANCH_DEBUG_SELECTOR,
            ] {
                let widget = cx
                    .debug_bounds(selector)
                    .unwrap_or_else(|| panic!("{selector} is rendered in the title bar"));
                assert_eq!(
                    widget.size.height,
                    px(expected_height),
                    "{selector} is {expected_height} px tall like the MainToolbar combo pills in {density:?} density"
                );
            }

            let branch_widgets = cx
                .debug_bounds(WORKTREE_AND_BRANCH_DEBUG_SELECTOR)
                .expect("the worktree and branch widgets are rendered in the title bar");
            cx.simulate_mouse_move(branch_widgets.center(), None, Modifiers::none());
            cx.run_until_parked();
            let (hover, scale_factor) = cx.update(|window, cx| {
                (
                    ToolbarWidgetColors::on_frame(cx).hover,
                    window.scale_factor(),
                )
            });
            let hovered_control = quads_inside(cx, branch_widgets)
                .into_iter()
                .find(|quad| quad.background == Background::from(hover))
                .expect("a hovered widget paints its fill");
            assert_eq!(
                hovered_control.corner_radii.top_left,
                ScaledPixels(f32::from(ui::GLASS_RADIUS_MEDIUM) * scale_factor),
                "the widget uses the glass control radius in {density:?} density"
            );
            assert_covers(hovered_control.bounds, branch_widgets.scale(scale_factor));
            cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    async fn an_open_widget_popup_paints_the_hover_fill_and_no_pressed_fill(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let widget = cx
            .debug_bounds("TOOLBAR_WIDGET-Version Control")
            .expect("a project without a repository shows the Version Control widget");

        cx.simulate_click(widget.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("MENU_ITEM-Create Git Repository…")
                .is_some(),
            "clicking the widget opens its popup"
        );
        cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
        cx.run_until_parked();

        let colors = cx.update(|_, cx| ToolbarWidgetColors::on_frame(cx));
        let fills = fills_inside(cx, widget);
        assert!(
            fills.contains(&Background::from(colors.hover)),
            "while its popup is shown the widget keeps the hover fill"
        );
        assert!(
            !fills.contains(&Background::from(colors.open)),
            "an open widget is not drawn pressed"
        );
    }

    #[gpui::test]
    async fn search_field_is_glass_and_brightens_on_hover_and_press(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let (glass_fill, colors) = cx.update(|_, cx| {
            (
                Background::from(
                    cx.theme()
                        .colors()
                        .elevated_surface_background
                        .opacity(ui::GLASS_TINT),
                ),
                ToolbarWidgetColors::on_frame(cx),
            )
        });
        let search_field = cx
            .debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR)
            .expect("the Search Everywhere field is rendered in the title bar");

        assert!(
            fills_inside(cx, search_field).contains(&glass_fill),
            "at rest the search field sits on a glass control"
        );

        cx.simulate_mouse_move(search_field.center(), None, Modifiers::none());
        cx.run_until_parked();
        assert!(
            fills_inside(cx, search_field).contains(&Background::from(colors.hover)),
            "hovering the search field brightens it"
        );

        cx.simulate_mouse_down(search_field.center(), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(
            fills_inside(cx, search_field).contains(&Background::from(colors.open)),
            "pressing the search field paints the pressed fill"
        );
        cx.simulate_mouse_up(
            point(px(1.), px(300.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(point(px(1.), px(300.)), None, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn version_control_and_search_field_are_glass_controls_without_live_blur(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let controls = [
            "TOOLBAR_WIDGET-Version Control",
            SEARCH_FIELD_DEBUG_SELECTOR,
        ];
        let (glass_fill, hairline, scale_factor) = cx.update(|window, cx| {
            (
                Background::from(
                    cx.theme()
                        .colors()
                        .elevated_surface_background
                        .opacity(ui::GLASS_TINT),
                ),
                ToolbarWidgetColors::on_frame(cx).hairline,
                window.scale_factor(),
            )
        });
        for selector in controls {
            let bounds = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is rendered in the title bar"));
            let quads = quads_inside(cx, bounds);
            let fill_quad = quads
                .iter()
                .find(|quad| quad.background == glass_fill)
                .unwrap_or_else(|| panic!("{selector} paints its glass fill"));
            assert_eq!(
                fill_quad.corner_radii.top_left,
                ScaledPixels(f32::from(ui::GLASS_RADIUS_MEDIUM) * scale_factor),
                "{selector} is a rounded rectangle, not a capsule"
            );
            assert_covers(fill_quad.bounds, bounds.scale(scale_factor));
            assert!(
                quads.iter().any(|quad| quad.border_color == hairline
                    && quad.border_widths.any(|width| *width > ScaledPixels(0.))),
                "{selector} draws its hairline edge"
            );
            let backdrops = cx.update(|window, _| window.painted_backdrops());
            assert!(
                !backdrops.iter().any(|backdrop| backdrop
                    .bounds
                    .contains(&bounds.scale(scale_factor).center())),
                "{selector} uses no live blur"
            );
        }
    }

    #[gpui::test]
    async fn with_reduce_transparency_the_controls_take_opaque_theme_colours(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        cx.set_reduce_transparency(true);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let (colors, scale_factor) =
            cx.update(|window, cx| (ToolbarWidgetColors::current(cx), window.scale_factor()));

        for selector in [
            "TOOLBAR_WIDGET-Version Control",
            SEARCH_FIELD_DEBUG_SELECTOR,
        ] {
            let bounds = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is rendered in the title bar"));
            let quads = quads_inside(cx, bounds);
            let fill_quad = quads
                .iter()
                .find(|quad| quad.background == Background::from(colors.rest))
                .unwrap_or_else(|| panic!("{selector} paints an opaque fill"));
            assert!(
                quads.iter().any(|quad| quad.border_color == colors.border
                    && quad.border_widths.any(|width| *width > ScaledPixels(0.))),
                "{selector} draws its theme border"
            );
            assert_eq!(
                fill_quad.corner_radii.top_left,
                ScaledPixels(f32::from(ui::COMPONENT_CORNER_RADII.toolbar_widget) * scale_factor)
            );
        }
    }

    #[gpui::test]
    async fn title_bar_paints_no_fill_picture_or_blur_of_its_own(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let bounds = cx
            .debug_bounds(platform_title_bar::PLATFORM_TITLE_BAR_DEBUG_SELECTOR)
            .expect("the platform title bar is rendered");
        let scale_factor = cx.update(|window, _| window.scale_factor());
        let scaled_bounds = bounds.scale(scale_factor);
        let (quads, backdrops) =
            cx.update(|window, _| (window.painted_quads(), window.painted_backdrops()));
        assert!(
            !quads.iter().any(|quad| quad.bounds == scaled_bounds),
            "the frame shows through the title bar"
        );
        assert!(
            !backdrops
                .iter()
                .any(|backdrop| backdrop.bounds.contains(&scaled_bounds.center())),
            "the title bar has no live blur"
        );
    }

    #[gpui::test]
    async fn clicking_the_search_field_does_not_arm_the_window_drag(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let search_field = cx
            .debug_bounds(SEARCH_FIELD_DEBUG_SELECTOR)
            .expect("the Search Everywhere field is rendered in the title bar");
        let empty_title_bar = point(search_field.right() + px(40.), search_field.center().y);

        cx.simulate_mouse_move(search_field.center(), None, Modifiers::none());
        cx.simulate_mouse_down(search_field.center(), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(search_field.center(), MouseButton::Left, Modifiers::none());
        // The test window's `start_window_move` is unimplemented, so a drag left armed by the
        // press would panic on this move across the title bar.
        cx.simulate_mouse_move(empty_title_bar, None, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn detached_head_shows_the_short_hash_like_intellij(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar_with_repository(
            cx,
            Some(TestRepository {
                branch: None,
                upstream: None,
                head_sha: Some(DETACHED_HEAD_SHA),
            }),
        )
        .await;

        assert!(
            cx.debug_bounds("TOOLBAR_WIDGET-01234567").is_some(),
            "a detached HEAD shows its 8 character hash as the widget text"
        );
        assert_eq!(
            cx.debug_bounds("TOOLBAR_WIDGET-Create Branch"),
            None,
            "the widget does not turn into a Create Branch button"
        );
        assert_eq!(
            cx.debug_bounds(VERSION_CONTROL_SETUP_DEBUG_SELECTOR),
            None,
            "a repository in detached HEAD still has its VCS widget"
        );
    }

    #[gpui::test]
    async fn project_without_a_repository_shows_the_version_control_widget(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, None).await;
        let project_tabs = cx
            .debug_bounds(PROJECT_TABS_DEBUG_SELECTOR)
            .expect("the project tabs are rendered in the title bar");
        let version_control = cx
            .debug_bounds(VERSION_CONTROL_SETUP_DEBUG_SELECTOR)
            .expect("a project without a repository keeps IntelliJ's VCS widget");
        assert!(
            cx.debug_bounds("TOOLBAR_WIDGET-Version Control").is_some(),
            "the widget reads Version Control"
        );
        assert!(
            project_tabs.right() <= version_control.left(),
            "the VCS widget ends the row after the project tabs"
        );

        cx.simulate_click(version_control.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("MENU_ITEM-Create Git Repository…")
                .is_some(),
            "its popup offers to create a Git repository"
        );
    }

    #[gpui::test]
    async fn a_repository_shows_the_branch_widget_instead_of_version_control(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        assert!(
            cx.debug_bounds(WORKTREE_AND_BRANCH_DEBUG_SELECTOR)
                .is_some()
        );
        assert_eq!(cx.debug_bounds(VERSION_CONTROL_SETUP_DEBUG_SELECTOR), None);
    }

    #[gpui::test]
    async fn toolbar_widget_icons_keep_intellij_logical_sizes(cx: &mut TestAppContext) {
        let (_workspace, _title_bar, cx) = open_project_title_bar_with_upstream(
            cx,
            Some("main"),
            Some(UpstreamTrackingStatus {
                ahead: 1,
                behind: 2,
            }),
        )
        .await;
        let rem_size = cx.update(|window, _| window.rem_size());
        assert_ne!(
            rem_size,
            px(16.),
            "the default ui_font_size would shrink rem-based icons"
        );

        for (icon_size, scale) in [(None, 1.), (Some(21), 1.5)] {
            update_user_settings(cx, |settings| {
                settings.title_bar.get_or_insert_default().icon_size = icon_size;
            });
            for (selector, side) in [
                (toolbar_widgets::TOOLBAR_WIDGET_ICON_DEBUG_SELECTOR, 16.),
                (toolbar_widgets::TOOLBAR_WIDGET_CHEVRON_DEBUG_SELECTOR, 16.),
                ("title_bar_incoming_commits", 12.),
                ("title_bar_outgoing_commits", 12.),
            ] {
                let bounds = cx
                    .debug_bounds(selector)
                    .unwrap_or_else(|| panic!("{selector} is rendered in the title bar"));
                assert_square(bounds, side * scale, selector);
            }
        }
    }

    #[test]
    fn project_widget_tooltip_is_the_project_folder_relative_to_home() {
        let project_name = SharedString::new_static("Flint");
        let project_path = util::paths::home_dir().join("IdeaProjects").join("Flint");

        assert_eq!(
            project_widget_tooltip(&project_name, Some(project_path.as_path())),
            "~/IdeaProjects/Flint"
        );
        assert_eq!(
            project_widget_tooltip(&project_name, Some(Path::new("/opt/flint"))),
            "/opt/flint"
        );
        assert_eq!(project_widget_tooltip(&project_name, None), "Flint");
    }

    async fn open_title_bar_with_configured_repository(
        cx: &mut TestAppContext,
        configure: impl FnOnce(&project::FakeFs, &Path),
    ) -> &mut VisualTestContext {
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            PlatformTitleBar::init(cx);
            app_state
        });
        let dot_git = Path::new(PROJECT_ROOT).join(".git");
        app_state
            .fs
            .create_dir(&dot_git)
            .await
            .expect("git directory should be created");
        configure(&app_state.fs.as_fake(), &dot_git);
        let project = Project::test(app_state.fs.clone(), [Path::new(PROJECT_ROOT)], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace =
            multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
        workspace.update_in(cx, |workspace, window, cx| {
            let title_bar = cx.new(|cx| TitleBar::new("title-bar", workspace, None, window, cx));
            workspace.set_titlebar_item(title_bar.into(), window, cx);
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    async fn an_operation_in_progress_prefixes_the_branch_widget_like_intellij(
        cx: &mut TestAppContext,
    ) {
        let cx = open_title_bar_with_configured_repository(cx, |fs, dot_git| {
            fs.set_branch_name(dot_git, Some("main"));
            fs.set_head_for_repo(dot_git, &[], DETACHED_HEAD_SHA);
            fs.set_operation_in_progress_for_repo(dot_git, Some(RepositoryOperation::Merge));
        })
        .await;
        assert!(
            cx.debug_bounds("TOOLBAR_WIDGET-Merging main").is_some(),
            "a merge in progress shows \"Merging main\""
        );
        assert_eq!(cx.debug_bounds("TOOLBAR_WIDGET-main"), None);
    }

    #[gpui::test]
    async fn a_detached_head_on_a_tag_shows_the_tag_name(cx: &mut TestAppContext) {
        let cx = open_title_bar_with_configured_repository(cx, |fs, dot_git| {
            fs.set_head_for_repo(dot_git, &[], DETACHED_HEAD_SHA);
            fs.set_branch_name(dot_git, None::<String>);
            fs.insert_tags(dot_git, &[("v2.0", DETACHED_HEAD_SHA)]);
        })
        .await;
        assert!(
            cx.debug_bounds("TOOLBAR_WIDGET-v2.0").is_some(),
            "a detached HEAD on a tag shows the tag instead of the hash"
        );
        assert_eq!(cx.debug_bounds("TOOLBAR_WIDGET-01234567"), None);
    }

    #[gpui::test]
    async fn a_detached_head_lists_tags_again_only_when_head_moves(cx: &mut TestAppContext) {
        const RETAGGED_SHA: &str = "89abcdef0123456789abcdef0123456789abcdef";
        const NEXT_HEAD_SHA: &str = "fedcba9876543210fedcba9876543210fedcba98";
        let dot_git = Path::new(PROJECT_ROOT).join(".git");
        let mut fake_fs = None;
        let cx = open_title_bar_with_configured_repository(cx, |fs, dot_git| {
            fake_fs = Some(project::Fs::as_fake(fs));
            fs.set_head_for_repo(dot_git, &[], DETACHED_HEAD_SHA);
            fs.set_branch_name(dot_git, None::<String>);
            fs.insert_tags(dot_git, &[("v2.0", DETACHED_HEAD_SHA)]);
        })
        .await;
        let fs = fake_fs.expect("the repository should be configured");
        assert!(cx.debug_bounds("TOOLBAR_WIDGET-v2.0").is_some());

        // Listing the tags again would find none on HEAD and show its hash.
        fs.insert_tags(&dot_git, &[("v2.0", RETAGGED_SHA)]);
        fs.insert_file(Path::new(PROJECT_ROOT).join("notes.txt"), b"draft".to_vec())
            .await;
        fs.set_status_for_repo(
            &dot_git,
            &[("notes.txt", git::status::FileStatus::Untracked)],
        );
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("TOOLBAR_WIDGET-v2.0").is_some(),
            "a change to the statuses keeps the tag found for the same HEAD"
        );

        fs.insert_tags(&dot_git, &[("v3.0", NEXT_HEAD_SHA)]);
        fs.set_head_for_repo(&dot_git, &[], NEXT_HEAD_SHA);
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("TOOLBAR_WIDGET-v3.0").is_some(),
            "a moved HEAD lists the tags again"
        );
    }

    #[test]
    fn a_head_tag_is_reused_only_for_the_commit_it_was_found_at() {
        let lookup = HeadTagLookup {
            head_sha: Some(SharedString::new_static("aaaa")),
            tag: Some(SharedString::new_static("v1")),
        };
        let untagged = HeadTagLookup {
            head_sha: Some(SharedString::new_static("aaaa")),
            tag: None,
        };
        let head = SharedString::new_static("aaaa");
        let other_head = SharedString::new_static("bbbb");

        assert_eq!(
            reusable_head_tag(Some(&lookup), Some(&head)),
            Some(Some(SharedString::new_static("v1")))
        );
        assert_eq!(
            reusable_head_tag(Some(&untagged), Some(&head)),
            Some(None),
            "a commit without a tag is remembered too"
        );
        assert_eq!(reusable_head_tag(Some(&lookup), Some(&other_head)), None);
        assert_eq!(reusable_head_tag(Some(&lookup), None), None);
        assert_eq!(reusable_head_tag(None, Some(&head)), None);
    }

    #[test]
    fn the_branch_widget_text_follows_intellij_for_operations_and_detached_heads() {
        let state = |operation, head_tag: Option<&str>| RepositoryWidgetState {
            operation,
            head_tag: head_tag.map(|tag| SharedString::from(tag.to_string())),
            rebased_branch: None,
        };
        let present = |branch, operation, head_tag| {
            branch_widget_presentation(branch, Some("0123abcd"), &state(operation, head_tag))
                .expect("the widget has a text")
        };
        for (operation, text) in [
            (RepositoryOperation::Merge, "Merging main"),
            (RepositoryOperation::Rebase, "Rebasing main"),
            (RepositoryOperation::CherryPick, "Cherry-picking in main"),
            (RepositoryOperation::Revert, "Reverting in main"),
        ] {
            let presentation = present(Some("main"), Some(operation), None);
            assert_eq!(presentation.text, text);
            assert_eq!(presentation.icon, BranchWidgetIcon::Warning);
        }
        assert_eq!(
            present(Some("main"), Some(RepositoryOperation::Rebase), None).tooltip,
            BranchWidgetTooltip::RebaseInProgress
        );
        assert_eq!(
            present(Some("main"), Some(RepositoryOperation::Merge), None).tooltip,
            BranchWidgetTooltip::Branch
        );

        let normal = present(Some("main"), None, None);
        assert_eq!(normal.text, "main");
        assert_eq!(normal.icon, BranchWidgetIcon::Branch);

        let tag = present(None, None, Some("v1.0"));
        assert_eq!(tag.text, "v1.0");
        assert_eq!(tag.icon, BranchWidgetIcon::Tag);
        assert_eq!(tag.tooltip, BranchWidgetTooltip::DetachedHead);

        let detached = present(None, None, None);
        assert_eq!(detached.text, "0123abcd");
        assert_eq!(detached.icon, BranchWidgetIcon::Warning);

        let rebasing = |rebased_branch: Option<&str>| {
            branch_widget_presentation(
                None,
                Some("0123abcd"),
                &RepositoryWidgetState {
                    operation: Some(RepositoryOperation::Rebase),
                    head_tag: None,
                    rebased_branch: rebased_branch.map(|name| SharedString::from(name.to_string())),
                },
            )
            .expect("the widget has a text")
        };
        assert_eq!(
            rebasing(Some("feature")).text,
            "Rebasing feature",
            "HEAD is detached during a rebase, so the rebased branch names it"
        );
        assert_eq!(rebasing(None).text, "Rebasing 0123abcd");
    }

    #[test]
    fn long_branch_names_are_cut_in_the_middle_at_eighty_characters() {
        let long_name = format!("feature/{}-12345", "x".repeat(100));
        let presentation =
            branch_widget_presentation(Some(&long_name), None, &RepositoryWidgetState::default())
                .expect("the widget has a text");
        assert_eq!(presentation.text.chars().count(), 79);
        assert!(presentation.text.ends_with("\u{2026}12345"));
        let short = "a".repeat(84);
        assert_eq!(
            branch_widget_presentation(Some(&short), None, &RepositoryWidgetState::default())
                .map(|presentation| presentation.text),
            Some(short)
        );
    }

    #[test]
    fn the_branch_tooltip_names_the_root_only_with_several_repositories() {
        assert_eq!(branch_widget_tooltip_meta(None, None), None);
        assert_eq!(
            branch_widget_tooltip_meta(Some("api"), None).as_deref(),
            Some("Root: api")
        );
        assert_eq!(
            branch_widget_tooltip_meta(Some("api"), Some("1 incoming commit")).as_deref(),
            Some("Root: api\n1 incoming commit")
        );
        assert_eq!(
            branch_widget_tooltip_meta(None, Some("1 incoming commit")).as_deref(),
            Some("1 incoming commit")
        );
    }

    #[test]
    fn branch_tooltip_lists_incoming_and_outgoing_commits_like_intellij() {
        assert_eq!(branch_widget_tooltip_title("main"), "Git Branch: main");
        assert_eq!(incoming_outgoing_tooltip(0, 0), None);
        assert_eq!(
            incoming_outgoing_tooltip(1, 0).as_deref(),
            Some("1 incoming commit")
        );
        assert_eq!(
            incoming_outgoing_tooltip(0, 3).as_deref(),
            Some("3 outgoing commits")
        );
        assert_eq!(
            incoming_outgoing_tooltip(2, 1).as_deref(),
            Some("2 incoming and 1 outgoing commits")
        );
    }

    #[test]
    fn test_foreign_path_style_does_not_use_repository_identity_as_name_anchor() {
        let (common_dir, foreign_path_style) = match PathStyle::local() {
            PathStyle::Unix => (Path::new(r"C:\repos\zed"), PathStyle::Windows),
            PathStyle::Windows => (Path::new("/repos/zed"), PathStyle::Unix),
        };
        let repository_identity_path = repo_identity_path_if_local(common_dir, foreign_path_style);

        assert_eq!(
            linked_worktree_name_anchor(None, repository_identity_path, true),
            None
        );
    }

    #[test]
    fn test_local_path_style_uses_bare_repository_worktree_name() {
        let (repository_identity_path, work_directory_path) = match PathStyle::local() {
            PathStyle::Unix => (
                Path::new("/repos/zed"),
                Path::new("/worktrees/zed/plum-warbler/zed"),
            ),
            PathStyle::Windows => (
                Path::new(r"C:\repos\zed"),
                Path::new(r"C:\worktrees\zed\plum-warbler\zed"),
            ),
        };

        let repository_identity_path =
            repo_identity_path_if_local(repository_identity_path, PathStyle::local());
        let name_anchor_path = linked_worktree_name_anchor(None, repository_identity_path, true);

        assert_eq!(
            name_anchor_path.and_then(|name_anchor_path| {
                linked_worktree_short_name(name_anchor_path, work_directory_path)
            }),
            Some("plum-warbler".into())
        );
    }

    mod pure_logic {
        use super::*;
        use git::status::TrackedSummary;
        use proptest::prelude::*;

        fn shared(text: &str) -> SharedString {
            SharedString::from(text.to_string())
        }

        fn widget_state(
            operation: Option<RepositoryOperation>,
            head_tag: Option<&str>,
            rebased_branch: Option<&str>,
        ) -> RepositoryWidgetState {
            RepositoryWidgetState {
                operation,
                head_tag: head_tag.map(shared),
                rebased_branch: rebased_branch.map(shared),
            }
        }

        fn tracked(added: usize, modified: usize, deleted: usize) -> TrackedSummary {
            TrackedSummary {
                added,
                modified,
                deleted,
            }
        }

        fn summary(
            index: TrackedSummary,
            worktree: TrackedSummary,
            conflict: usize,
            untracked: usize,
        ) -> GitSummary {
            GitSummary {
                index,
                worktree,
                conflict,
                untracked,
                count: 0,
            }
        }

        #[test]
        fn separators_sit_only_between_two_plain_tabs() {
            for (highlighted, expected) in [
                (vec![], vec![]),
                (vec![false], vec![false]),
                (vec![true], vec![false]),
                (vec![false, false], vec![true, false]),
                (vec![true, false], vec![false, false]),
                (vec![false, true], vec![false, false]),
                (vec![false, false, false], vec![true, true, false]),
                (vec![false, true, false], vec![false, false, false]),
                (vec![true, false, false], vec![false, true, false]),
                (vec![false, false, true], vec![true, false, false]),
                (vec![true, true, true], vec![false, false, false]),
            ] {
                assert_eq!(
                    project_tab_separators(&highlighted),
                    expected,
                    "{highlighted:?}"
                );
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig {
                cases: 256,
                failure_persistence: None,
                ..ProptestConfig::default()
            })]

            #[test]
            fn a_separator_follows_a_tab_exactly_when_it_and_the_next_are_plain(
                highlighted in prop::collection::vec(any::<bool>(), 0..20),
            ) {
                let separators = project_tab_separators(&highlighted);
                prop_assert_eq!(separators.len(), highlighted.len());
                prop_assert_eq!(separators.last().copied().unwrap_or(false), false);
                for (index, separator) in separators.iter().enumerate() {
                    let next_plain = highlighted.get(index + 1).is_some_and(|next| !next);
                    prop_assert_eq!(*separator, !highlighted[index] && next_plain);
                }
            }

            #[test]
            fn incoming_and_outgoing_counts_read_back_from_the_tooltip(
                incoming in 0u32..5_000,
                outgoing in 0u32..5_000,
            ) {
                let tooltip = incoming_outgoing_tooltip(incoming, outgoing);
                prop_assert_eq!(tooltip.is_none(), incoming == 0 && outgoing == 0);
                if let Some(tooltip) = tooltip {
                    let numbers: Vec<u32> = tooltip
                        .split(' ')
                        .filter_map(|word| word.parse().ok())
                        .collect();
                    let expected: Vec<u32> =
                        [incoming, outgoing].into_iter().filter(|count| *count > 0).collect();
                    prop_assert_eq!(numbers, expected);
                }
            }
        }

        #[test]
        fn the_short_sha_is_the_first_eight_characters() {
            for (sha, expected) in [
                ("", ""),
                ("abc", "abc"),
                ("0123abcd", "0123abcd"),
                ("0123abcd9", "0123abcd"),
                ("0123456789abcdef0123456789abcdef01234567", "01234567"),
                ("ünïcödé-sha", "ünïcödé-"),
            ] {
                assert_eq!(short_sha(sha), expected, "{sha:?}");
            }
        }

        #[test]
        fn the_branch_icon_shows_the_worst_working_tree_change() {
            let clean = TrackedSummary::UNCHANGED;
            let fallback = Color::Muted;
            for (status, expected) in [
                (
                    summary(clean, clean, 0, 0),
                    (IconName::GitBranch, Color::Muted),
                ),
                (
                    summary(clean, clean, 1, 0),
                    (IconName::Warning, Color::VersionControlConflict),
                ),
                (
                    summary(tracked(1, 1, 1), tracked(1, 1, 1), 1, 1),
                    (IconName::Warning, Color::VersionControlConflict),
                ),
                (
                    summary(tracked(0, 1, 0), clean, 0, 0),
                    (IconName::SquareDot, Color::VersionControlModified),
                ),
                (
                    summary(clean, tracked(0, 1, 0), 0, 0),
                    (IconName::SquareDot, Color::VersionControlModified),
                ),
                (
                    summary(tracked(1, 0, 1), tracked(0, 1, 0), 0, 3),
                    (IconName::SquareDot, Color::VersionControlModified),
                ),
                (
                    summary(tracked(1, 0, 0), clean, 0, 0),
                    (IconName::SquarePlus, Color::VersionControlAdded),
                ),
                (
                    summary(clean, clean, 0, 1),
                    (IconName::SquarePlus, Color::VersionControlAdded),
                ),
                (
                    summary(clean, tracked(1, 0, 1), 0, 0),
                    (IconName::SquarePlus, Color::VersionControlAdded),
                ),
                (
                    summary(tracked(0, 0, 1), clean, 0, 0),
                    (IconName::SquareMinus, Color::VersionControlDeleted),
                ),
                (
                    summary(clean, tracked(0, 0, usize::MAX), 0, 0),
                    (IconName::SquareMinus, Color::VersionControlDeleted),
                ),
            ] {
                assert_eq!(branch_status_icon(status, fallback), expected, "{status:?}");
            }
        }

        #[test]
        fn the_worktree_widget_names_the_worktree_being_made() {
            let main = SharedString::new_static("main");
            assert_eq!(worktree_display_label(&main, None, false), main);
            assert_eq!(worktree_display_label(&main, None, true), main);
            let feature = shared("feature/ветка");
            assert_eq!(
                worktree_display_label(&main, Some(&feature), false),
                shared("Creating feature/ветка…")
            );
            assert_eq!(
                worktree_display_label(&main, Some(&feature), true),
                shared("Loading feature/ветка…")
            );
            assert_eq!(
                worktree_display_label(&main, Some(&SharedString::default()), false),
                shared("Creating …")
            );
        }

        #[test]
        fn the_branch_tooltip_text_follows_the_widget_state() {
            let text = |tooltip, branch, root, incoming_outgoing| {
                let (title, meta) =
                    branch_widget_tooltip_text(tooltip, branch, root, incoming_outgoing);
                (title.to_string(), meta)
            };
            let detached = (DETACHED_HEAD_TOOLTIP.to_string(), None);
            let rebasing = (REBASE_IN_PROGRESS_TOOLTIP.to_string(), None);
            assert_eq!(
                text(
                    BranchWidgetTooltip::DetachedHead,
                    Some("main"),
                    Some("flint"),
                    Some("1 incoming commit")
                ),
                detached
            );
            assert_eq!(
                text(BranchWidgetTooltip::Branch, None, Some("flint"), None),
                detached
            );
            assert_eq!(
                text(BranchWidgetTooltip::RebaseInProgress, None, None, None),
                detached
            );
            assert_eq!(
                text(
                    BranchWidgetTooltip::RebaseInProgress,
                    Some("main"),
                    Some("flint"),
                    None
                ),
                rebasing
            );
            assert_eq!(
                text(BranchWidgetTooltip::Branch, Some("main"), None, None),
                ("Git Branch: main".to_string(), None)
            );
            assert_eq!(
                text(
                    BranchWidgetTooltip::Branch,
                    Some("feature/ü"),
                    Some("flint"),
                    None
                ),
                (
                    "Git Branch: feature/ü".to_string(),
                    Some("Root: flint".to_string())
                )
            );
            assert_eq!(
                text(
                    BranchWidgetTooltip::Branch,
                    Some("main"),
                    Some("flint"),
                    Some("2 incoming and 1 outgoing commits")
                ),
                (
                    "Git Branch: main".to_string(),
                    Some("Root: flint\n2 incoming and 1 outgoing commits".to_string())
                )
            );
        }

        #[test]
        fn the_tooltip_meta_lists_the_root_then_the_commits() {
            assert_eq!(branch_widget_tooltip_meta(None, None), None);
            assert_eq!(
                branch_widget_tooltip_meta(Some("flint"), None).as_deref(),
                Some("Root: flint")
            );
            assert_eq!(
                branch_widget_tooltip_meta(None, Some("3 outgoing commits")).as_deref(),
                Some("3 outgoing commits")
            );
            assert_eq!(
                branch_widget_tooltip_meta(Some(""), Some("")).as_deref(),
                Some("Root: \n")
            );
            assert_eq!(branch_widget_tooltip_title(""), "Git Branch: ");
            assert_eq!(branch_widget_tooltip_title("ветка"), "Git Branch: ветка");
        }

        #[test]
        fn incoming_and_outgoing_lines_pluralize_each_direction() {
            for (incoming, outgoing, expected) in [
                (0, 0, None),
                (1, 0, Some("1 incoming commit")),
                (2, 0, Some("2 incoming commits")),
                (0, 1, Some("1 outgoing commit")),
                (0, 7, Some("7 outgoing commits")),
                (1, 1, Some("1 incoming and 1 outgoing commits")),
                (
                    u32::MAX,
                    u32::MAX,
                    Some("4294967295 incoming and 4294967295 outgoing commits"),
                ),
            ] {
                assert_eq!(
                    incoming_outgoing_tooltip(incoming, outgoing).as_deref(),
                    expected,
                    "{incoming} in, {outgoing} out"
                );
            }
        }

        #[test]
        fn a_tab_without_a_path_shows_its_name_as_the_tooltip() {
            let name = shared("flint");
            assert_eq!(project_widget_tooltip(&name, None), name);
            assert_eq!(
                project_widget_tooltip(&name, Some(Path::new("/opt/projects/ветка"))),
                shared("/opt/projects/ветка")
            );
        }

        #[test]
        fn the_name_anchor_prefers_the_main_worktree() {
            let main = Path::new("/repo");
            let identity = Path::new("/repo/.git");
            for (main_path, identity_path, linked, expected) in [
                (Some(main), Some(identity), true, Some(main)),
                (Some(main), Some(identity), false, Some(main)),
                (Some(main), None, true, Some(main)),
                (None, Some(identity), true, Some(identity)),
                (None, Some(identity), false, None),
                (None, None, true, None),
                (None, None, false, None),
            ] {
                assert_eq!(
                    linked_worktree_name_anchor(main_path, identity_path, linked),
                    expected,
                    "{main_path:?} {identity_path:?} {linked}"
                );
            }
        }

        #[test]
        fn the_branch_widget_has_no_text_without_a_branch_tag_or_commit() {
            assert_eq!(
                branch_widget_presentation(None, None, &RepositoryWidgetState::default()),
                None
            );
            assert_eq!(
                branch_widget_presentation(
                    None,
                    None,
                    &widget_state(Some(RepositoryOperation::Merge), None, None)
                ),
                None
            );
            assert_eq!(
                branch_widget_presentation(None, Some(""), &RepositoryWidgetState::default()),
                Some(BranchWidgetPresentation {
                    text: String::new(),
                    icon: BranchWidgetIcon::Warning,
                    tooltip: BranchWidgetTooltip::DetachedHead,
                })
            );
        }

        #[test]
        fn only_a_rebase_names_the_rebased_branch() {
            for (operation, expected_text) in [
                (RepositoryOperation::Merge, "Merging 0123abcd"),
                (
                    RepositoryOperation::CherryPick,
                    "Cherry-picking in 0123abcd",
                ),
                (RepositoryOperation::Revert, "Reverting in 0123abcd"),
                (RepositoryOperation::Rebase, "Rebasing feature"),
            ] {
                let presentation = branch_widget_presentation(
                    None,
                    Some("0123abcd"),
                    &widget_state(Some(operation), Some("v1.0"), Some("feature")),
                );
                let expected_tooltip = if operation == RepositoryOperation::Rebase {
                    BranchWidgetTooltip::RebaseInProgress
                } else {
                    BranchWidgetTooltip::DetachedHead
                };
                assert_eq!(
                    presentation,
                    Some(BranchWidgetPresentation {
                        text: expected_text.to_string(),
                        icon: BranchWidgetIcon::Warning,
                        tooltip: expected_tooltip,
                    }),
                    "{operation:?}"
                );
            }
        }

        #[test]
        fn a_checked_out_branch_wins_over_a_tag_and_the_rebased_branch() {
            assert_eq!(
                branch_widget_presentation(
                    Some("main"),
                    Some("0123abcd"),
                    &widget_state(None, Some("v1.0"), Some("feature"))
                ),
                Some(BranchWidgetPresentation {
                    text: "main".to_string(),
                    icon: BranchWidgetIcon::Branch,
                    tooltip: BranchWidgetTooltip::Branch,
                })
            );
            assert_eq!(
                branch_widget_presentation(
                    Some("main"),
                    None,
                    &widget_state(Some(RepositoryOperation::Rebase), None, Some("feature"))
                )
                .map(|presentation| presentation.text),
                Some("Rebasing main".to_string())
            );
        }

        #[test]
        fn long_names_are_cut_in_every_widget_text() {
            let long_name = format!("{}-tail5", "x".repeat(200));
            let cut = git_ui_core::truncate_branch_name(&long_name, MAX_BRANCH_NAME_LENGTH);
            assert_eq!(cut.chars().count(), MAX_BRANCH_NAME_LENGTH - 1);
            assert_eq!(
                branch_widget_presentation(None, None, &widget_state(None, Some(&long_name), None))
                    .map(|presentation| presentation.text),
                Some(cut.clone())
            );
            assert_eq!(
                branch_widget_presentation(
                    Some(&long_name),
                    None,
                    &widget_state(Some(RepositoryOperation::Merge), None, None)
                )
                .map(|presentation| presentation.text),
                Some(format!("Merging {cut}"))
            );
            assert_eq!(
                branch_widget_presentation(
                    None,
                    Some(&long_name),
                    &RepositoryWidgetState::default()
                )
                .map(|presentation| presentation.text),
                Some(long_name.clone()),
                "a hash is never cut"
            );
        }
    }

    #[test]
    fn project_tab_metrics_default_scale_matches_base_constants() {
        let metrics = ProjectTabMetrics::scaled(1.0);
        assert_eq!(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT);
        assert_eq!(metrics.tab_padding_x, PROJECT_TAB_PADDING_X);
        assert_eq!(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP);
        assert_eq!(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH);
        assert_eq!(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH);
        assert_eq!(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET);
        assert_eq!(metrics.tabs_gap, PROJECT_TABS_GAP);
    }

    #[test]
    fn project_tab_metrics_scale_to_concrete_values_for_common_icon_sizes() {
        let one_and_a_half = ProjectTabMetrics::scaled(1.5);
        assert_eq!(one_and_a_half.close_slot, px(30.));
        assert_eq!(one_and_a_half.tab_padding_x, px(9.));
        assert_eq!(one_and_a_half.tab_close_gap, px(9.));
        assert_eq!(one_and_a_half.tab_min_width, px(108.));
        assert_eq!(one_and_a_half.tab_max_width, px(330.));
        assert_eq!(one_and_a_half.tab_fill_inset, px(1.5));
        assert_eq!(one_and_a_half.tabs_gap, px(15.));

        let double = ProjectTabMetrics::scaled(2.0);
        assert_eq!(double.close_slot, px(40.));
        assert_eq!(double.tab_padding_x, px(12.));
        assert_eq!(double.tab_close_gap, px(12.));
        assert_eq!(double.tab_min_width, px(144.));
        assert_eq!(double.tab_max_width, px(440.));
        assert_eq!(double.tab_fill_inset, px(2.));
        assert_eq!(double.tabs_gap, px(20.));
    }

    #[test]
    fn project_tab_metrics_small_scale_stays_positive_and_ordered() {
        let small = ProjectTabMetrics::scaled(10.0 / 14.0);
        let baseline = ProjectTabMetrics::scaled(1.0);

        assert!(small.close_slot > px(0.));
        assert!(small.tab_padding_x > px(0.));
        assert!(small.tab_close_gap > px(0.));
        assert!(small.tab_min_width > px(0.));
        assert!(small.tab_max_width > px(0.));
        assert!(small.tab_fill_inset > px(0.));
        assert!(small.tabs_gap > px(0.));

        assert!(small.close_slot < baseline.close_slot);
        assert!(small.tab_padding_x < baseline.tab_padding_x);
        assert!(small.tab_close_gap < baseline.tab_close_gap);
        assert!(small.tab_min_width < baseline.tab_min_width);
        assert!(small.tab_max_width < baseline.tab_max_width);
        assert!(small.tab_fill_inset < baseline.tab_fill_inset);
        assert!(small.tabs_gap < baseline.tabs_gap);

        assert!(small.tab_min_width < small.tab_max_width);
        let horizontal_chrome =
            small.tab_padding_x * 2. + small.close_slot * 2. + small.tab_close_gap * 2.;
        assert!(
            small.tab_min_width > horizontal_chrome,
            "even a small scale must leave room for the label: min_width={:?} chrome={:?}",
            small.tab_min_width,
            horizontal_chrome
        );
    }

    #[test]
    fn project_tab_metrics_scale_all_dimensions_linearly() {
        for scale in [0.5_f32, 10.0 / 14.0, 1.0, 21.0 / 14.0, 2.0, 32.0 / 14.0] {
            let metrics = ProjectTabMetrics::scaled(scale);
            assert_eq!(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
            assert_eq!(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
            assert_eq!(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
            assert_eq!(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
            assert_eq!(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
            assert_eq!(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
            assert_eq!(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
        }
    }

    #[test]
    fn project_tab_metrics_horizontal_chrome_grows_with_scale_and_preserves_label_room() {
        let baseline = ProjectTabMetrics::scaled(1.0);
        let baseline_chrome =
            baseline.tab_padding_x * 2. + baseline.close_slot * 2. + baseline.tab_close_gap * 2.;
        let baseline_label_room = baseline.tab_min_width - baseline_chrome;
        assert_eq!(baseline_chrome, px(64.));
        assert_eq!(baseline_label_room, px(8.));

        for scale in [10.0 / 14.0, 1.0, 1.5, 2.0] {
            let metrics = ProjectTabMetrics::scaled(scale);
            let chrome =
                metrics.tab_padding_x * 2. + metrics.close_slot * 2. + metrics.tab_close_gap * 2.;
            let label_room = metrics.tab_min_width - chrome;
            let chrome_delta = (f32::from(chrome) - f32::from(baseline_chrome * scale)).abs();
            let label_room_delta =
                (f32::from(label_room) - f32::from(baseline_label_room * scale)).abs();
            assert!(
                chrome_delta < 0.01,
                "chrome scales linearly at {scale}: {chrome:?} vs {:?}",
                baseline_chrome * scale
            );
            assert!(
                label_room_delta < 0.01,
                "label room scales linearly at {scale}: {label_room:?} vs {:?}",
                baseline_label_room * scale
            );
            assert!(label_room > px(0.));
            assert!(metrics.tab_max_width - chrome > label_room);
        }
    }

    #[gpui::test]
    async fn project_tab_metrics_match_rendered_tab_bounds_across_icon_scales_and_font_sizes(
        cx: &mut TestAppContext,
    ) {
        let (_workspace, _title_bar, cx) = open_project_title_bar(cx, Some("main")).await;

        let configurations = [
            (Some(10), 14., 1.),
            (None, 16., 1.),
            (Some(21), 16., 1.),
            (Some(28), 16., 1.),
            (Some(21), 20., 1.),
            (Some(28), 20., 2.),
        ];
        for (icon_size, ui_font_size, scale_factor) in configurations {
            update_user_settings(cx, |settings| {
                settings.title_bar.get_or_insert_default().icon_size = icon_size;
                settings.theme.ui_font_size = Some(ui_font_size.into());
            });
            cx.update(|window, cx| {
                theme_settings::setup_ui_font(window, cx);
            });
            cx.simulate_scale_factor_change(scale_factor);
            cx.run_until_parked();

            let icon_scale =
                cx.update(|_, cx| ui::chrome_icon_scale(ChromeRegion::TitleBar, cx).unwrap_or(1.));
            let metrics = ProjectTabMetrics::scaled(icon_scale);
            let description = format!(
                "icon_size={icon_size:?}, ui_font_size={ui_font_size}, scale_factor={scale_factor}, icon_scale={icon_scale}"
            );

            let tab = cx
                .debug_bounds("PROJECT_TAB-flint")
                .unwrap_or_else(|| panic!("project tab is rendered at {description}"));
            cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
            cx.run_until_parked();

            let tab = cx
                .debug_bounds("PROJECT_TAB-flint")
                .unwrap_or_else(|| panic!("project tab is rendered at {description}"));
            let label = cx
                .debug_bounds("PROJECT_TAB_LABEL-flint")
                .unwrap_or_else(|| panic!("project tab label is rendered at {description}"));
            let close_button = cx
                .debug_bounds("PROJECT_TAB_CLOSE-flint")
                .unwrap_or_else(|| panic!("project tab close button is rendered at {description}"));

            let close_width_delta =
                (f32::from(close_button.size.width) - f32::from(metrics.close_slot)).abs();
            let close_height_delta =
                (f32::from(close_button.size.height) - f32::from(metrics.close_slot)).abs();
            assert!(
                close_width_delta <= 1.0,
                "close slot width at {description}: actual={:?} expected={:?}",
                close_button.size.width,
                metrics.close_slot
            );
            assert!(
                close_height_delta <= 1.0,
                "close slot height at {description}: actual={:?} expected={:?}",
                close_button.size.height,
                metrics.close_slot
            );

            let left_chrome = label.left() - tab.left();
            let right_chrome = tab.right() - label.right();
            let expected_chrome =
                metrics.tab_padding_x + metrics.close_slot + metrics.tab_close_gap;
            let left_chrome_delta = (f32::from(left_chrome) - f32::from(expected_chrome)).abs();
            let right_chrome_delta = (f32::from(right_chrome) - f32::from(expected_chrome)).abs();
            assert!(
                left_chrome_delta <= 2.0,
                "left padding/gap/close-slot at {description}: actual={left_chrome:?} expected={expected_chrome:?}"
            );
            assert!(
                right_chrome_delta <= 2.0,
                "right padding/gap/close-slot at {description}: actual={right_chrome:?} expected={expected_chrome:?}"
            );

            let min_width = metrics.tab_min_width - metrics.tab_fill_inset * 2.;
            let max_width = metrics.tab_max_width - metrics.tab_fill_inset * 2.;
            assert!(
                tab.size.width + px(1.) >= min_width,
                "tab respects scaled min width at {description}: tab={tab:?} min={min_width:?}"
            );
            assert!(
                tab.size.width <= max_width + px(1.),
                "tab respects scaled max width at {description}: tab={tab:?} max={max_width:?}"
            );
            assert!(
                label.size.width > px(0.),
                "label has room at {description}: {label:?}"
            );
        }
    }
}

#[cfg(test)]
mod coverage_tests;

#[cfg(test)]
#[path = "title_bar_deep_tests.rs"]
mod title_bar_deep_tests;

#[cfg(test)]
#[path = "title_bar_metrics_mass_tests.rs"]
mod title_bar_metrics_mass_tests;

#[cfg(test)]
#[path = "title_bar_metrics_mass_tests_2.rs"]
mod title_bar_metrics_mass_tests_2;

#[cfg(test)]
#[path = "title_bar_metrics_mass_tests_3.rs"]
mod title_bar_metrics_mass_tests_3;
