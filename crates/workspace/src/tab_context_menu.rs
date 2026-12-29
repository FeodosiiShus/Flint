#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1312 lines")
)]
use crate::{
    OpenInTerminal, OpenTerminal, SplitDirection, ToggleFileFinder, Workspace,
    item::{ItemBufferKind, ItemHandle},
    pane::{
        CloseActiveItem, CloseAllItems, CloseItemsToTheLeft, CloseItemsToTheRight, CloseOtherItems,
        Event as PaneEvent, JoinAll, JoinIntoNext, Pane, ReopenClosedItem, SaveIntent,
        SplitAndMoveDown, SplitAndMoveRight, SplitDown, SplitMode, SplitRight, TogglePinTab,
    },
};
use git::{CopyFilePermalink, OpenFilePermalink};
use gpui::{
    Action, App, ClipboardItem, Context, Entity, EntityId, FocusHandle, SharedString, TaskExt,
    WeakEntity, Window,
};
use project::{Project, ProjectPath};
use std::{path::PathBuf, rc::Rc};
use ui::{ContextMenu, ContextMenuEntry};
use zed_actions::search_everywhere;

pub(crate) const TAB_BAR_MORE_MENU_TOOLTIP: &str = "Recent Files, Tab Actions, and More";
const COPY_PATH_SUBMENU_LABEL: &str = "Copy Path/Reference…";
const OPEN_IN_SUBMENU_LABEL: &str = "Open In";
const GIT_SUBMENU_LABEL: &str = "Git";
const CONFIGURE_EDITOR_TABS_SETTING_PATH: &str = "tab_bar.show";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabMenuCommand {
    Close,
    CloseOtherTabs,
    CloseAllTabs,
    CloseAllButPinned,
    CloseTabsToTheLeft,
    CloseTabsToTheRight,
    CopyAbsolutePath,
    CopyFileName,
    CopyContentRootPath,
    CopyRepositoryRootPath,
    SplitRight,
    SplitAndMoveRight,
    SplitDown,
    SplitAndMoveDown,
    Unsplit,
    UnsplitAll,
    PinTab,
    UnpinTab,
    KeepTabOpen,
    ConfigureEditorTabs,
    ReopenClosedTab,
    RevealInFinder,
    OpenInTerminal,
    OpenFilePermalink,
    CopyFilePermalink,
    RecentFiles,
    GoToFile,
}

impl TabMenuCommand {
    fn action(self) -> Option<Box<dyn Action>> {
        match self {
            Self::Close => Some(Box::new(CloseActiveItem {
                save_intent: None,
                close_pinned: true,
            })),
            Self::CloseOtherTabs => Some(Box::new(close_other_tabs_action())),
            Self::CloseAllTabs => Some(Box::new(close_all_tabs_action(true))),
            Self::CloseAllButPinned => Some(Box::new(close_all_tabs_action(false))),
            Self::CloseTabsToTheLeft => Some(Box::new(CloseItemsToTheLeft {
                close_pinned: false,
            })),
            Self::CloseTabsToTheRight => Some(Box::new(CloseItemsToTheRight {
                close_pinned: false,
            })),
            Self::CopyAbsolutePath => Some(Box::new(zed_actions::workspace::CopyPath)),
            Self::CopyContentRootPath => Some(Box::new(zed_actions::workspace::CopyRelativePath)),
            Self::CopyFileName | Self::CopyRepositoryRootPath | Self::KeepTabOpen => None,
            Self::SplitRight => Some(Box::new(SplitRight::default())),
            Self::SplitAndMoveRight => Some(Box::new(SplitAndMoveRight)),
            Self::SplitDown => Some(Box::new(SplitDown::default())),
            Self::SplitAndMoveDown => Some(Box::new(SplitAndMoveDown)),
            Self::Unsplit => Some(Box::new(JoinIntoNext)),
            Self::UnsplitAll => Some(Box::new(JoinAll)),
            Self::PinTab | Self::UnpinTab => Some(Box::new(TogglePinTab)),
            Self::ConfigureEditorTabs => Some(Box::new(configure_editor_tabs_action())),
            Self::ReopenClosedTab => Some(Box::new(ReopenClosedItem)),
            Self::RevealInFinder => Some(Box::new(zed_actions::editor::RevealInFileManager)),
            Self::OpenInTerminal => Some(Box::new(OpenInTerminal)),
            Self::OpenFilePermalink => Some(Box::new(OpenFilePermalink)),
            Self::CopyFilePermalink => Some(Box::new(CopyFilePermalink)),
            Self::RecentFiles => Some(Box::new(ToggleFileFinder::default())),
            Self::GoToFile => Some(Box::new(go_to_file_action())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TabMenuItem {
    Entry {
        label: &'static str,
        command: TabMenuCommand,
        enabled: bool,
    },
    Separator,
    Submenu {
        label: &'static str,
        items: Vec<TabMenuItem>,
    },
}

impl TabMenuItem {
    fn entry(label: &'static str, command: TabMenuCommand) -> Self {
        Self::Entry {
            label,
            command,
            enabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TabFileSnapshot {
    has_content_root_path: bool,
    has_repository_path: bool,
    is_local: bool,
    has_parent_directory: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TabMenuSnapshot {
    tab_count: usize,
    pinned_tab_count: usize,
    clicked_index: usize,
    is_preview: bool,
    can_split: bool,
    split_pane_count: usize,
    file: Option<TabFileSnapshot>,
}

pub(crate) fn tab_context_menu_items(snapshot: &TabMenuSnapshot) -> Vec<TabMenuItem> {
    let is_split = snapshot.split_pane_count > 1;
    let pinned_tab_count = snapshot.pinned_tab_count.min(snapshot.tab_count);
    let has_several_tabs = snapshot.tab_count > 1;
    let is_clicked_tab_pinned = snapshot.clicked_index < pinned_tab_count;
    let has_unpinned_tab_to_the_left = snapshot.clicked_index > pinned_tab_count;
    let has_unpinned_tab_to_the_right =
        (snapshot.clicked_index + 1).max(pinned_tab_count) < snapshot.tab_count;

    let mut items = vec![
        TabMenuItem::entry("Close", TabMenuCommand::Close),
        TabMenuItem::Entry {
            label: "Close Other Tabs",
            command: TabMenuCommand::CloseOtherTabs,
            enabled: has_several_tabs,
        },
        TabMenuItem::entry(close_all_tabs_label(is_split), TabMenuCommand::CloseAllTabs),
    ];
    if pinned_tab_count > 0 && pinned_tab_count < snapshot.tab_count {
        items.push(TabMenuItem::entry(
            if is_split {
                "Close All but Pinned In Group"
            } else {
                "Close All but Pinned"
            },
            TabMenuCommand::CloseAllButPinned,
        ));
    }
    if has_unpinned_tab_to_the_left {
        items.push(TabMenuItem::entry(
            "Close Tabs to the Left",
            TabMenuCommand::CloseTabsToTheLeft,
        ));
    }
    if has_unpinned_tab_to_the_right {
        items.push(TabMenuItem::entry(
            "Close Tabs to the Right",
            TabMenuCommand::CloseTabsToTheRight,
        ));
    }

    items.push(TabMenuItem::Separator);
    if let Some(file) = &snapshot.file {
        items.push(TabMenuItem::Submenu {
            label: COPY_PATH_SUBMENU_LABEL,
            items: copy_path_items(file),
        });
    }

    items.push(TabMenuItem::Separator);
    if snapshot.can_split {
        items.push(TabMenuItem::entry(
            "Split Right",
            TabMenuCommand::SplitRight,
        ));
    }
    if has_several_tabs {
        items.push(TabMenuItem::entry(
            "Split and Move Right",
            TabMenuCommand::SplitAndMoveRight,
        ));
    }
    if snapshot.can_split {
        items.push(TabMenuItem::entry("Split Down", TabMenuCommand::SplitDown));
    }
    if has_several_tabs {
        items.push(TabMenuItem::entry(
            "Split and Move Down",
            TabMenuCommand::SplitAndMoveDown,
        ));
    }
    items.extend(unsplit_items(snapshot.split_pane_count));

    items.push(TabMenuItem::Separator);
    items.push(if is_clicked_tab_pinned {
        TabMenuItem::entry("Unpin Tab", TabMenuCommand::UnpinTab)
    } else {
        TabMenuItem::entry("Pin Tab", TabMenuCommand::PinTab)
    });
    if snapshot.is_preview {
        items.push(TabMenuItem::entry(
            "Keep Tab Open",
            TabMenuCommand::KeepTabOpen,
        ));
    }
    items.push(TabMenuItem::entry(
        "Configure Editor Tabs…",
        TabMenuCommand::ConfigureEditorTabs,
    ));

    items.push(TabMenuItem::Separator);
    items.push(TabMenuItem::entry(
        "Reopen Closed Tab",
        TabMenuCommand::ReopenClosedTab,
    ));

    if let Some(file) = &snapshot.file {
        items.push(TabMenuItem::Separator);
        if file.is_local {
            items.push(TabMenuItem::Submenu {
                label: OPEN_IN_SUBMENU_LABEL,
                items: open_in_items(file),
            });
        }
        items.push(TabMenuItem::Separator);
        if file.has_repository_path {
            items.push(TabMenuItem::Submenu {
                label: GIT_SUBMENU_LABEL,
                items: vec![
                    TabMenuItem::entry("Open File Permalink", TabMenuCommand::OpenFilePermalink),
                    TabMenuItem::entry("Copy File Permalink", TabMenuCommand::CopyFilePermalink),
                ],
            });
        }
    }

    normalized(items)
}

pub(crate) fn tab_bar_more_menu_items(split_pane_count: usize) -> Vec<TabMenuItem> {
    let mut items = vec![
        TabMenuItem::entry("Recent Files", TabMenuCommand::RecentFiles),
        TabMenuItem::entry("Go to File…", TabMenuCommand::GoToFile),
        TabMenuItem::Separator,
        TabMenuItem::entry(
            close_all_tabs_label(split_pane_count > 1),
            TabMenuCommand::CloseAllTabs,
        ),
        TabMenuItem::entry("Reopen Closed Tab", TabMenuCommand::ReopenClosedTab),
        TabMenuItem::Separator,
    ];
    items.extend(unsplit_items(split_pane_count));
    items.push(TabMenuItem::Separator);
    items.push(TabMenuItem::entry(
        "Configure Editor Tabs…",
        TabMenuCommand::ConfigureEditorTabs,
    ));
    normalized(items)
}

fn close_all_tabs_label(is_split: bool) -> &'static str {
    if is_split {
        "Close All Tabs In Group"
    } else {
        "Close All Tabs"
    }
}

fn unsplit_items(split_pane_count: usize) -> Vec<TabMenuItem> {
    let mut items = Vec::new();
    if split_pane_count > 1 {
        items.push(TabMenuItem::entry("Unsplit", TabMenuCommand::Unsplit));
    }
    if split_pane_count > 2 {
        items.push(TabMenuItem::entry(
            "Unsplit All",
            TabMenuCommand::UnsplitAll,
        ));
    }
    items
}

fn copy_path_items(file: &TabFileSnapshot) -> Vec<TabMenuItem> {
    let mut items = vec![
        TabMenuItem::entry("Absolute Path", TabMenuCommand::CopyAbsolutePath),
        TabMenuItem::entry("File Name", TabMenuCommand::CopyFileName),
        TabMenuItem::Separator,
    ];
    if file.has_content_root_path {
        items.push(TabMenuItem::entry(
            "Path from Content Root",
            TabMenuCommand::CopyContentRootPath,
        ));
    }
    if file.has_repository_path {
        items.push(TabMenuItem::entry(
            "Path from Repository Root",
            TabMenuCommand::CopyRepositoryRootPath,
        ));
    }
    items
}

fn open_in_items(file: &TabFileSnapshot) -> Vec<TabMenuItem> {
    let mut items = vec![TabMenuItem::entry("Finder", TabMenuCommand::RevealInFinder)];
    if file.has_parent_directory {
        items.push(TabMenuItem::entry(
            "Terminal",
            TabMenuCommand::OpenInTerminal,
        ));
    }
    items
}

fn normalized(items: Vec<TabMenuItem>) -> Vec<TabMenuItem> {
    let mut result: Vec<TabMenuItem> = Vec::with_capacity(items.len());
    for item in items {
        match item {
            TabMenuItem::Separator => {
                if result
                    .last()
                    .is_some_and(|last| !matches!(last, TabMenuItem::Separator))
                {
                    result.push(TabMenuItem::Separator);
                }
            }
            TabMenuItem::Submenu { label, items } => {
                let items = normalized(items);
                if !items.is_empty() {
                    result.push(TabMenuItem::Submenu { label, items });
                }
            }
            entry @ TabMenuItem::Entry { .. } => result.push(entry),
        }
    }
    if matches!(result.last(), Some(TabMenuItem::Separator)) {
        result.pop();
    }
    result
}

fn close_other_tabs_action() -> CloseOtherItems {
    CloseOtherItems {
        save_intent: None,
        close_pinned: false,
    }
}

fn close_all_tabs_action(close_pinned: bool) -> CloseAllItems {
    CloseAllItems {
        save_intent: None,
        close_pinned,
    }
}

fn configure_editor_tabs_action() -> zed_actions::OpenSettingsAt {
    zed_actions::OpenSettingsAt {
        path: CONFIGURE_EDITOR_TABS_SETTING_PATH.to_string(),
        target: None,
    }
}

fn go_to_file_action() -> search_everywhere::Toggle {
    search_everywhere::Toggle {
        tab: Some(search_everywhere::Tab::Files),
    }
}

pub(crate) fn build_tab_context_menu(
    pane: &WeakEntity<Pane>,
    item_id: EntityId,
    menu_context: FocusHandle,
    extra_actions: Vec<(SharedString, Box<dyn Action>)>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let state = pane
        .upgrade()
        .and_then(|pane| tab_menu_state(&pane, item_id, cx));
    let (items, target) = match state {
        Some((snapshot, target)) => (tab_context_menu_items(&snapshot), Some(Rc::new(target))),
        None => (Vec::new(), None),
    };
    ContextMenu::build(window, cx, move |menu, _, _| {
        let menu = match &target {
            Some(target) => append_menu_items(menu, &items, target),
            None => menu,
        };
        let menu = if extra_actions.is_empty() {
            menu
        } else {
            extra_actions
                .into_iter()
                .fold(menu.separator(), |menu, (label, action)| {
                    menu.action(label, action)
                })
        };
        menu.context(menu_context)
    })
}

pub(crate) fn build_tab_bar_more_menu(
    pane: &WeakEntity<Pane>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<ContextMenu>> {
    let pane_entity = pane.upgrade()?;
    let items = tab_bar_more_menu_items(split_pane_count(&pane_entity, cx));
    let target = Rc::new(TabMenuTarget {
        pane: pane.clone(),
        workspace: pane_entity.read(cx).workspace.clone(),
        item_id: None,
        file: None,
    });
    Some(ContextMenu::build(window, cx, move |menu, _, _| {
        append_menu_items(menu, &items, &target)
    }))
}

fn append_menu_items(
    menu: ContextMenu,
    items: &[TabMenuItem],
    target: &Rc<TabMenuTarget>,
) -> ContextMenu {
    items.iter().fold(menu, |menu, item| match item {
        TabMenuItem::Separator => menu.separator(),
        TabMenuItem::Entry {
            label,
            command,
            enabled,
        } => {
            let command = *command;
            let target = target.clone();
            let entry = ContextMenuEntry::new(*label)
                .disabled(!*enabled)
                .handler(move |window, cx| target.run(command, window, cx));
            menu.item(match command.action() {
                Some(action) => entry.action(action),
                None => entry,
            })
        }
        TabMenuItem::Submenu { label, items } => {
            let items = items.clone();
            let target = target.clone();
            menu.submenu(*label, move |menu, _, _| {
                append_menu_items(menu, &items, &target)
            })
        }
    })
}

fn split_pane_count(pane: &Entity<Pane>, cx: &App) -> usize {
    pane.read(cx).workspace.upgrade().map_or(1, |workspace| {
        let panes = workspace.read(cx).panes();
        if panes.contains(pane) { panes.len() } else { 1 }
    })
}

fn tab_menu_state(
    pane: &Entity<Pane>,
    item_id: EntityId,
    cx: &App,
) -> Option<(TabMenuSnapshot, TabMenuTarget)> {
    let pane_state = pane.read(cx);
    let clicked_index = pane_state
        .items()
        .position(|item| item.item_id() == item_id)?;
    let item = pane_state.item_for_index(clicked_index)?;
    let file = tab_file_target(pane_state, item, cx);
    let tab_count = pane_state.items_len();
    let snapshot = TabMenuSnapshot {
        tab_count,
        pinned_tab_count: pane_state.pinned_count().min(tab_count),
        clicked_index,
        is_preview: pane_state.preview_item_id() == Some(item_id),
        can_split: item.can_split(cx),
        split_pane_count: split_pane_count(pane, cx),
        file: file.as_ref().map(TabFileTarget::snapshot),
    };
    let target = TabMenuTarget {
        pane: pane.downgrade(),
        workspace: pane_state.workspace.clone(),
        item_id: Some(item_id),
        file,
    };
    Some((snapshot, target))
}

fn tab_file_target(pane: &Pane, item: &dyn ItemHandle, cx: &App) -> Option<TabFileTarget> {
    if item.buffer_kind(cx) != ItemBufferKind::Singleton {
        return None;
    }
    let entry_id = item.project_entry_ids(cx).first().copied()?;
    let absolute_path = pane.entry_abs_path(entry_id, cx)?;
    let project_path = item.project_path(cx)?;
    let workspace = pane.workspace.upgrade()?;
    let project = workspace.read(cx).project().read(cx);
    let path_style = project.path_style(cx);
    let content_root_path = project
        .worktree_for_id(project_path.worktree_id, cx)
        .filter(|worktree| {
            worktree
                .read(cx)
                .root_entry()
                .is_some_and(|entry| entry.is_dir())
        })
        .map(|_| project_path.path.display(path_style).into_owned());
    let repository_root_path = project
        .git_store()
        .read(cx)
        .repository_and_path_for_project_path(&project_path, cx)
        .map(|(_, repository_path)| repository_path.display(path_style).into_owned());
    Some(TabFileTarget {
        project_path,
        absolute_path,
        content_root_path,
        repository_root_path,
        is_local: project.is_local(),
    })
}

struct TabFileTarget {
    project_path: ProjectPath,
    absolute_path: PathBuf,
    content_root_path: Option<String>,
    repository_root_path: Option<String>,
    is_local: bool,
}

impl TabFileTarget {
    fn snapshot(&self) -> TabFileSnapshot {
        TabFileSnapshot {
            has_content_root_path: self.content_root_path.is_some(),
            has_repository_path: self.repository_root_path.is_some(),
            is_local: self.is_local,
            has_parent_directory: self.absolute_path.parent().is_some(),
        }
    }
}

struct TabMenuTarget {
    pane: WeakEntity<Pane>,
    workspace: WeakEntity<Workspace>,
    item_id: Option<EntityId>,
    file: Option<TabFileTarget>,
}

impl TabMenuTarget {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn run(&self, command: TabMenuCommand, window: &mut Window, cx: &mut App) {
        match command {
            TabMenuCommand::Close => {
                self.update_clicked_item(window, cx, |pane, item_id, window, cx| {
                    pane.close_item_by_id(item_id, SaveIntent::Close, window, cx)
                        .detach_and_log_err(cx);
                })
            }
            TabMenuCommand::CloseOtherTabs => {
                self.update_clicked_item(window, cx, |pane, item_id, window, cx| {
                    pane.close_other_items(&close_other_tabs_action(), Some(item_id), window, cx)
                        .detach_and_log_err(cx);
                })
            }
            TabMenuCommand::CloseAllTabs => self.update_pane(window, cx, |pane, window, cx| {
                pane.close_all_items(&close_all_tabs_action(true), window, cx)
                    .detach_and_log_err(cx);
            }),
            TabMenuCommand::CloseAllButPinned => {
                self.update_pane(window, cx, |pane, window, cx| {
                    pane.close_all_items(&close_all_tabs_action(false), window, cx)
                        .detach_and_log_err(cx);
                })
            }
            TabMenuCommand::CloseTabsToTheLeft => {
                self.update_clicked_item(window, cx, |pane, item_id, window, cx| {
                    pane.close_items_to_the_left_by_id(
                        Some(item_id),
                        &CloseItemsToTheLeft {
                            close_pinned: false,
                        },
                        window,
                        cx,
                    )
                    .detach_and_log_err(cx);
                })
            }
            TabMenuCommand::CloseTabsToTheRight => {
                self.update_clicked_item(window, cx, |pane, item_id, window, cx| {
                    pane.close_items_to_the_right_by_id(
                        Some(item_id),
                        &CloseItemsToTheRight {
                            close_pinned: false,
                        },
                        window,
                        cx,
                    )
                    .detach_and_log_err(cx);
                })
            }
            TabMenuCommand::CopyAbsolutePath => self.copy_file_text(cx, |file| {
                Some(file.absolute_path.to_string_lossy().into_owned())
            }),
            TabMenuCommand::CopyFileName => self.copy_file_text(cx, |file| {
                file.absolute_path
                    .file_name()
                    .map(|file_name| file_name.to_string_lossy().into_owned())
            }),
            TabMenuCommand::CopyContentRootPath => {
                self.copy_file_text(cx, |file| file.content_root_path.clone())
            }
            TabMenuCommand::CopyRepositoryRootPath => {
                self.copy_file_text(cx, |file| file.repository_root_path.clone())
            }
            TabMenuCommand::SplitRight => {
                self.split_clicked_item(SplitDirection::Right, SplitMode::ClonePane, window, cx)
            }
            TabMenuCommand::SplitAndMoveRight => {
                self.split_clicked_item(SplitDirection::Right, SplitMode::MovePane, window, cx)
            }
            TabMenuCommand::SplitDown => {
                self.split_clicked_item(SplitDirection::Down, SplitMode::ClonePane, window, cx)
            }
            TabMenuCommand::SplitAndMoveDown => {
                self.split_clicked_item(SplitDirection::Down, SplitMode::MovePane, window, cx)
            }
            TabMenuCommand::Unsplit => {
                self.update_pane(window, cx, |_, _, cx| cx.emit(PaneEvent::JoinIntoNext))
            }
            TabMenuCommand::UnsplitAll => {
                self.update_pane(window, cx, |_, _, cx| cx.emit(PaneEvent::JoinAll))
            }
            TabMenuCommand::PinTab => {
                self.update_clicked_index(window, cx, |pane, index, window, cx| {
                    pane.pin_tab_at(index, window, cx)
                })
            }
            TabMenuCommand::UnpinTab => {
                self.update_clicked_index(window, cx, |pane, index, window, cx| {
                    pane.unpin_tab_at(index, window, cx)
                })
            }
            TabMenuCommand::KeepTabOpen => {
                self.update_clicked_item(window, cx, |pane, item_id, _, cx| {
                    pane.unpreview_item_if_preview(item_id);
                    cx.notify();
                })
            }
            TabMenuCommand::ReopenClosedTab => {
                if let Some(workspace) = self.workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        workspace
                            .reopen_closed_item(window, cx)
                            .detach_and_log_err(cx);
                    });
                }
            }
            TabMenuCommand::RevealInFinder => {
                if let Some(file) = &self.file {
                    cx.reveal_path(&file.absolute_path);
                }
            }
            TabMenuCommand::OpenInTerminal => {
                if let Some(directory) = self
                    .file
                    .as_ref()
                    .and_then(|file| file.absolute_path.parent())
                {
                    window.dispatch_action(
                        Box::new(OpenTerminal {
                            working_directory: directory.to_path_buf(),
                            local: false,
                        }),
                        cx,
                    );
                }
            }
            TabMenuCommand::OpenFilePermalink => {
                if let Some((project, project_path)) = self.file_project(cx) {
                    crate::open_file_permalink(
                        project,
                        project_path,
                        self.workspace.clone(),
                        window,
                        cx,
                    );
                }
            }
            TabMenuCommand::CopyFilePermalink => {
                if let Some((project, project_path)) = self.file_project(cx) {
                    crate::copy_file_permalink(
                        project,
                        project_path,
                        self.workspace.clone(),
                        window,
                        cx,
                    );
                }
            }
            TabMenuCommand::ConfigureEditorTabs
            | TabMenuCommand::RecentFiles
            | TabMenuCommand::GoToFile => {
                if let Some(action) = command.action() {
                    window.dispatch_action(action, cx);
                }
            }
        }
    }

    fn update_pane(
        &self,
        window: &mut Window,
        cx: &mut App,
        update: impl FnOnce(&mut Pane, &mut Window, &mut Context<Pane>),
    ) {
        if let Some(pane) = self.pane.upgrade() {
            pane.update(cx, |pane, cx| update(pane, window, cx));
        }
    }

    fn update_clicked_item(
        &self,
        window: &mut Window,
        cx: &mut App,
        update: impl FnOnce(&mut Pane, EntityId, &mut Window, &mut Context<Pane>),
    ) {
        if let Some(item_id) = self.item_id {
            self.update_pane(window, cx, |pane, window, cx| {
                update(pane, item_id, window, cx)
            });
        }
    }

    fn update_clicked_index(
        &self,
        window: &mut Window,
        cx: &mut App,
        update: impl FnOnce(&mut Pane, usize, &mut Window, &mut Context<Pane>),
    ) {
        self.update_clicked_item(window, cx, |pane, item_id, window, cx| {
            if let Some(index) = pane.index_for_item_id(item_id) {
                update(pane, index, window, cx);
            }
        });
    }

    fn split_clicked_item(
        &self,
        direction: SplitDirection,
        mode: SplitMode,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.update_clicked_index(window, cx, |pane, index, window, cx| {
            pane.activate_item(index, true, true, window, cx);
            pane.split(direction, mode, window, cx);
        });
    }

    fn copy_file_text(&self, cx: &mut App, text: impl FnOnce(&TabFileTarget) -> Option<String>) {
        if let Some(text) = self.file.as_ref().and_then(text) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn file_project(&self, cx: &App) -> Option<(Entity<Project>, ProjectPath)> {
        let file = self.file.as_ref()?;
        let workspace = self.workspace.upgrade()?;
        let project = workspace.read(cx).project().clone();
        Some((project, file.project_path.clone()))
    }
}

#[cfg(test)]
mod tests;
