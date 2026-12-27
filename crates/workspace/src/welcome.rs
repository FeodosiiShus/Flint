use crate::{
    NewFile, Open, OpenMode, PathList, RecentWorkspace, SerializedWorkspaceLocation, Workspace,
    WorkspaceSettings,
    item::{Item, ItemEvent},
    persistence::WorkspaceDb,
};
use git::Clone as GitClone;
use gpui::WeakEntity;
use gpui::{
    Action, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement, ParentElement, Render, Styled, Task, TaskExt, Window, actions,
};
use menu::{Confirm, SelectNext, SelectPrevious};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::{DefaultOpenBehavior, Settings};
use ui::{
    BackgroundImageArea, BackgroundImageTarget, ButtonLike, ButtonSize, GLASS_RADIUS_XSMALL,
    KeyBinding, ListSubHeader, Vector, VectorName, background_image_layer, has_background_image,
    prelude::*, raised_fill, strong_text,
};
use util::ResultExt;
use util::paths::PathExt as _;
use zed_actions::{Extensions, OpenKeymap, OpenSettings, command_palette};

#[derive(PartialEq, Clone, Debug, Deserialize, Serialize, JsonSchema, Action)]
#[action(namespace = welcome)]
#[serde(transparent)]
pub struct OpenRecentProject {
    pub index: usize,
}

actions!(
    zed,
    [
        /// Show the Zed welcome screen
        ShowWelcome
    ]
);

pub fn init(cx: &mut App) {
    cx.on_action(|_: &ShowWelcome, cx| {
        crate::with_active_or_new_workspace(cx, |workspace, window, cx| {
            workspace
                .with_local_workspace(window, cx, |workspace, window, cx| {
                    let existing_welcome_page = workspace
                        .active_pane()
                        .read(cx)
                        .items()
                        .find_map(|item| item.downcast::<WelcomePage>());

                    if let Some(existing_welcome_page) = existing_welcome_page {
                        workspace.activate_item(&existing_welcome_page, true, true, window, cx);
                    } else {
                        let welcome_page = cx
                            .new(|cx| WelcomePage::new(workspace.weak_handle(), false, window, cx));
                        workspace.add_item_to_active_pane(
                            Box::new(welcome_page),
                            None,
                            true,
                            window,
                            cx,
                        )
                    }
                })
                .detach_and_log_err(cx);
        });
    });

    crate::register_serializable_item::<WelcomePage>(cx);
}

#[derive(IntoElement)]
struct SectionButton {
    label: SharedString,
    detail: Option<SharedString>,
    icon: IconName,
    action: Box<dyn Action>,
    tab_index: usize,
    focus_handle: FocusHandle,
}

impl SectionButton {
    fn new(
        label: impl Into<SharedString>,
        icon: IconName,
        action: &dyn Action,
        tab_index: usize,
        focus_handle: FocusHandle,
    ) -> Self {
        Self {
            label: label.into(),
            detail: None,
            icon,
            action: action.boxed_clone(),
            tab_index,
            focus_handle,
        }
    }

    fn with_detail(mut self, detail: Option<SharedString>) -> Self {
        self.detail = detail;
        self
    }
}

impl RenderOnce for SectionButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = format!("onb-button-{}-{}", self.label, self.tab_index);
        let key_binding = KeyBinding::for_action_in(&*self.action, &self.focus_handle, cx);
        let action = self.action;
        let confirm_action = action.boxed_clone();
        let click_focus_handle = self.focus_handle;
        let confirm_focus_handle = click_focus_handle.clone();
        let aria_label = self.label.clone();

        div()
            .w_full()
            .on_action(move |_: &Confirm, window: &mut Window, cx: &mut App| {
                confirm_focus_handle.dispatch_action(confirm_action.as_ref(), window, cx);
            })
            .child(
                ButtonLike::new(id)
                    .full_width()
                    .size(ButtonSize::Default)
                    .height(px(28.).into())
                    .horizontal_padding(px(8.), px(8.))
                    .tab_index(self.tab_index as isize)
                    .aria_label(aria_label)
                    .on_click(move |_, window, cx| {
                        click_focus_handle.dispatch_action(&*action, window, cx)
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .justify_between()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap(px(8.))
                                    .child(
                                        Icon::new(self.icon)
                                            .color(Color::Muted)
                                            .size(IconSize::Medium),
                                    )
                                    .child(Label::new(self.label).truncate())
                                    .when_some(self.detail, |row, detail| {
                                        row.child(
                                            Label::new(detail)
                                                .size(LabelSize::Small)
                                                .color(Color::Placeholder)
                                                .truncate(),
                                        )
                                    }),
                            )
                            .child(key_binding),
                    ),
            )
    }
}

enum SectionVisibility {
    Always,
}

impl SectionVisibility {
    fn is_visible(&self) -> bool {
        match self {
            SectionVisibility::Always => true,
        }
    }
}

struct SectionEntry {
    icon: IconName,
    title: &'static str,
    action: &'static dyn Action,
    visibility_guard: SectionVisibility,
}

impl SectionEntry {
    fn render(&self, button_index: usize, focus: &FocusHandle) -> Option<impl IntoElement> {
        self.visibility_guard.is_visible().then(|| {
            SectionButton::new(
                self.title,
                self.icon,
                self.action,
                button_index,
                focus.clone(),
            )
        })
    }
}

const CONTENT: (Section<4>, Section<3>) = (
    Section {
        title: "Get Started",
        entries: [
            SectionEntry {
                icon: IconName::Plus,
                title: "New File",
                action: &NewFile,
                visibility_guard: SectionVisibility::Always,
            },
            SectionEntry {
                icon: IconName::FolderOpen,
                title: "Open Project",
                action: &Open::DEFAULT,
                visibility_guard: SectionVisibility::Always,
            },
            SectionEntry {
                icon: IconName::CloudDownload,
                title: "Clone Repository",
                action: &GitClone,
                visibility_guard: SectionVisibility::Always,
            },
            SectionEntry {
                icon: IconName::ListCollapse,
                title: "Open Command Palette",
                action: &command_palette::Toggle,
                visibility_guard: SectionVisibility::Always,
            },
        ],
    },
    Section {
        title: "Configure",
        entries: [
            SectionEntry {
                icon: IconName::Settings,
                title: "Open Settings",
                action: &OpenSettings,
                visibility_guard: SectionVisibility::Always,
            },
            SectionEntry {
                icon: IconName::Keyboard,
                title: "Customize Keymaps",
                action: &OpenKeymap,
                visibility_guard: SectionVisibility::Always,
            },
            SectionEntry {
                icon: IconName::Blocks,
                title: "Explore Extensions",
                action: &Extensions {
                    category_filter: None,
                    id: None,
                },
                visibility_guard: SectionVisibility::Always,
            },
        ],
    },
);

struct Section<const COLS: usize> {
    title: &'static str,
    entries: [SectionEntry; COLS],
}

impl<const COLS: usize> Section<COLS> {
    fn render(
        self,
        index_offset: usize,
        focus: &FocusHandle,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement {
        v_flex()
            .w_full()
            .child(section_heading(self.title, window, cx))
            .children(
                self.entries
                    .iter()
                    .enumerate()
                    .filter_map(|(index, entry)| entry.render(index_offset + index, focus)),
            )
    }
}

fn section_heading(title: &'static str, window: &Window, cx: &App) -> impl IntoElement {
    let leading =
        (px(8.) - DynamicSpacing::Base02.rems(cx).to_pixels(window.rem_size())).max(px(0.));
    div().w_full().pl(leading).child(ListSubHeader::new(title))
}

pub struct WelcomePage {
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    fallback_to_recent_projects: bool,
    recent_workspaces: Option<Vec<RecentWorkspace>>,
}

impl WelcomePage {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        fallback_to_recent_projects: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        cx.on_focus(&focus_handle, window, |_, _, cx| cx.notify())
            .detach();

        if fallback_to_recent_projects {
            let fs = workspace
                .upgrade()
                .map(|ws| ws.read(cx).app_state().fs.clone());
            let db = WorkspaceDb::global(cx);
            cx.spawn_in(window, async move |this: WeakEntity<Self>, cx| {
                let Some(fs) = fs else { return };
                let workspaces = db
                    .recent_project_workspaces(fs.as_ref())
                    .await
                    .log_err()
                    .unwrap_or_default();

                this.update(cx, |this, cx| {
                    this.recent_workspaces = Some(workspaces);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }

        WelcomePage {
            workspace,
            focus_handle,
            fallback_to_recent_projects,
            recent_workspaces: None,
        }
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_next(cx);
        cx.notify();
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_prev(cx);
        cx.notify();
    }

    fn open_recent_project(
        &mut self,
        action: &OpenRecentProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(recent_workspaces) = &self.recent_workspaces
            && let Some(workspace) = recent_workspaces.get(action.index)
        {
            let paths = workspace.paths.paths().to_vec();
            let open_mode = match WorkspaceSettings::get_global(cx).default_open_behavior {
                DefaultOpenBehavior::ExistingWindow => OpenMode::Activate,
                DefaultOpenBehavior::NewWindow => OpenMode::NewWindow,
            };
            self.workspace
                .update(cx, |workspace, cx| {
                    workspace
                        .open_workspace_for_paths(open_mode, paths, window, cx)
                        .detach_and_log_err(cx);
                })
                .log_err();
        }
    }

    fn render_recent_project_section(
        &self,
        recent_projects: Vec<impl IntoElement>,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement {
        v_flex()
            .w_full()
            .child(section_heading("Recent Projects", window, cx))
            .children(recent_projects)
    }

    fn render_greeting(&self, welcome_label: &'static str, cx: &App) -> impl IntoElement {
        h_flex()
            .flex_none()
            .px(px(8.))
            .gap(px(12.))
            .child(
                Vector::new(
                    VectorName::ZedLogo,
                    gpui::rems(32. / 15.),
                    gpui::rems(44. / 15.),
                )
                .color(Color::Custom(strong_text(cx))),
            )
            .child(
                v_flex()
                    .flex_none()
                    .child(
                        Label::new(welcome_label)
                            .size(LabelSize::Custom(gpui::rems(18. / 15.)))
                            .color(Color::Custom(strong_text(cx)))
                            .weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        Label::new("The editor for what's next")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    ),
            )
    }

    fn render_recent_project_loading(&self, window: &Window, cx: &App) -> impl IntoElement {
        let skeleton_row = |width: f32| {
            h_flex()
                .h(px(28.))
                .px(px(8.))
                .gap(px(8.))
                .child(
                    div()
                        .w(px(16.))
                        .h(px(16.))
                        .flex_none()
                        .rounded(GLASS_RADIUS_XSMALL)
                        .bg(raised_fill(cx)),
                )
                .child(
                    div()
                        .w(px(width))
                        .h(px(8.))
                        .flex_none()
                        .rounded(GLASS_RADIUS_XSMALL)
                        .bg(raised_fill(cx)),
                )
        };

        v_flex()
            .w_full()
            .child(section_heading("Recent Projects", window, cx))
            .child(skeleton_row(120.))
            .child(skeleton_row(156.))
            .child(skeleton_row(72.))
    }

    fn render_recent_project(
        &self,
        project_index: usize,
        tab_index: usize,
        location: &SerializedWorkspaceLocation,
        paths: &PathList,
    ) -> impl IntoElement {
        let name = project_name(paths);
        let detail = recent_project_detail(paths);

        let (icon, title) = match location {
            SerializedWorkspaceLocation::Local => (IconName::Folder, name),
        };

        SectionButton::new(
            title,
            icon,
            &OpenRecentProject {
                index: project_index,
            },
            tab_index,
            self.focus_handle.clone(),
        )
        .with_detail(detail)
    }
}

impl Render for WelcomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (first_section, second_section) = CONTENT;
        let first_section_entries = first_section.entries.len();
        let recent_projects = self
            .recent_workspaces
            .as_ref()
            .into_iter()
            .flatten()
            .take(5)
            .enumerate()
            .map(|(index, workspace)| {
                self.render_recent_project(
                    index,
                    first_section_entries + index,
                    &workspace.location,
                    &workspace.identity_paths,
                )
            })
            .collect::<Vec<_>>();

        let showing_recent_projects =
            self.fallback_to_recent_projects && !recent_projects.is_empty();
        let second_section = if self.fallback_to_recent_projects && self.recent_workspaces.is_none()
        {
            self.render_recent_project_loading(window, cx)
                .into_any_element()
        } else if showing_recent_projects {
            self.render_recent_project_section(recent_projects, window, cx)
                .into_any_element()
        } else {
            second_section
                .render(first_section_entries, &self.focus_handle, window, cx)
                .into_any_element()
        };

        let welcome_label: &'static str = if self.fallback_to_recent_projects {
            "Welcome back to Flint"
        } else {
            "Welcome to Flint"
        };

        let shows_empty_frame_image = self.fallback_to_recent_projects
            && has_background_image(BackgroundImageTarget::EmptyFrame, window, cx);
        let background_image_target = if shows_empty_frame_image {
            BackgroundImageTarget::EmptyFrame
        } else {
            BackgroundImageTarget::EditorAndTools
        };

        h_flex()
            .key_context("Welcome")
            .track_focus(&self.focus_handle(cx))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::open_recent_project))
            .size_full()
            .bg(cx.theme().colors().editor_background)
            .justify_center()
            .child(background_image_layer(
                background_image_target,
                BackgroundImageArea::Window,
                cx.theme().colors().editor_background,
                true,
                gpui::Corners::default(),
            ))
            .child(
                v_flex()
                    .id("welcome-content")
                    .p(px(32.))
                    .size_full()
                    .items_center()
                    .justify_center()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(448.))
                            .flex_none()
                            .gap(px(24.))
                            .child(self.render_greeting(welcome_label, cx))
                            .child(first_section.render(
                                Default::default(),
                                &self.focus_handle,
                                window,
                                cx,
                            ))
                            .child(second_section),
                    ),
            )
    }
}

impl EventEmitter<ItemEvent> for WelcomePage {}

impl Focusable for WelcomePage {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Item for WelcomePage {
    type Event = ItemEvent;

    fn tab_content_text(&self, _detail: usize, _cx: &App) -> SharedString {
        SharedString::new_static("Welcome")
    }

    fn show_toolbar(&self) -> bool {
        false
    }

    fn to_item_events(event: &Self::Event, f: &mut dyn FnMut(crate::item::ItemEvent)) {
        f(*event)
    }
}

impl crate::SerializableItem for WelcomePage {
    fn serialized_item_kind() -> &'static str {
        "WelcomePage"
    }

    fn cleanup(
        workspace_id: crate::WorkspaceId,
        alive_items: Vec<crate::ItemId>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<gpui::Result<()>> {
        crate::delete_unloaded_items(
            alive_items,
            workspace_id,
            "welcome_pages",
            &persistence::WelcomePagesDb::global(cx),
            cx,
        )
    }

    fn deserialize(
        _project: Entity<project::Project>,
        workspace: gpui::WeakEntity<Workspace>,
        workspace_id: crate::WorkspaceId,
        item_id: crate::ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<gpui::Result<Entity<Self>>> {
        if persistence::WelcomePagesDb::global(cx)
            .get_welcome_page(item_id, workspace_id)
            .ok()
            .is_some_and(|is_open| is_open)
        {
            Task::ready(Ok(
                cx.new(|cx| WelcomePage::new(workspace, false, window, cx))
            ))
        } else {
            Task::ready(Err(anyhow::anyhow!("No welcome page to deserialize")))
        }
    }

    fn serialize(
        &mut self,
        workspace: &mut Workspace,
        item_id: crate::ItemId,
        _closing: bool,
        cx: &mut Context<Self>,
    ) -> Option<Task<gpui::Result<()>>> {
        let workspace_id = workspace.database_id()?;
        let db = persistence::WelcomePagesDb::global(cx);
        Some(cx.background_spawn(
            async move { db.save_welcome_page(item_id, workspace_id, true).await },
        ))
    }

    fn should_serialize(&self, event: &Self::Event) -> bool {
        event == &ItemEvent::UpdateTab
    }
}

mod persistence {
    use crate::WorkspaceDb;
    use db::{
        query,
        sqlez::{domain::Domain, thread_safe_connection::ThreadSafeConnection},
        sqlez_macros::sql,
    };

    pub struct WelcomePagesDb(ThreadSafeConnection);

    impl Domain for WelcomePagesDb {
        const NAME: &str = stringify!(WelcomePagesDb);

        const MIGRATIONS: &[&str] = (&[sql!(
                    CREATE TABLE welcome_pages (
                        workspace_id INTEGER,
                        item_id INTEGER UNIQUE,
                        is_open INTEGER DEFAULT FALSE,

                        PRIMARY KEY(workspace_id, item_id),
                        FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                        ON DELETE CASCADE
                    ) STRICT;
        )]);
    }

    db::static_connection!(WelcomePagesDb, [WorkspaceDb]);

    impl WelcomePagesDb {
        query! {
            pub async fn save_welcome_page(
                item_id: crate::ItemId,
                workspace_id: crate::WorkspaceId,
                is_open: bool
            ) -> Result<()> {
                INSERT OR REPLACE INTO welcome_pages(item_id, workspace_id, is_open)
                VALUES (?, ?, ?)
            }
        }

        query! {
            pub fn get_welcome_page(
                item_id: crate::ItemId,
                workspace_id: crate::WorkspaceId
            ) -> Result<bool> {
                SELECT is_open
                FROM welcome_pages
                WHERE item_id = ? AND workspace_id = ?
            }
        }
    }
}

fn recent_project_detail(paths: &PathList) -> Option<SharedString> {
    paths
        .paths()
        .first()
        .map(|path| path.compact().display().to_string().into())
}

fn project_name(paths: &PathList) -> String {
    let joined = paths
        .paths()
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .collect::<Vec<_>>()
        .join(", ");
    if joined.is_empty() {
        "Untitled".to_string()
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_project_name_empty() {
        let paths = PathList::new::<&str>(&[]);
        assert_eq!(project_name(&paths), "Untitled");
    }

    #[test]
    fn test_project_name_single() {
        let paths = PathList::new(&["/home/user/my-project"]);
        assert_eq!(project_name(&paths), "my-project");
    }

    #[test]
    fn test_project_name_multiple() {
        // PathList sorts lexicographically, so filenames appear in alpha order
        let paths = PathList::new(&["/home/user/zed", "/home/user/api"]);
        assert_eq!(project_name(&paths), "api, zed");
    }

    #[test]
    fn test_project_name_root_path_filtered() {
        // A bare root "/" has no file_name(), falls back to "Untitled"
        let paths = PathList::new(&["/"]);
        assert_eq!(project_name(&paths), "Untitled");
    }
}
