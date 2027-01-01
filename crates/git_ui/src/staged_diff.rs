#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1005 lines")
)]
use crate::diff_multibuffer::hunk_controls::{
    hunk_controls, next_hunk_button, previous_hunk_button, stage_toggle_button,
};
use crate::{diff_multibuffer::DiffMultibuffer, git_panel::GitPanelAddon};
use anyhow::{Context as _, Result};
use buffer_diff::DiffHunkStatus;
use editor::{DiffHunkRenderer, Editor, EditorEvent, SplittableEditor};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, SharedString,
    Subscription, Task, WeakEntity,
};
use language::Capability;
use project::{
    Project, ProjectPath,
    git_store::diff_buffer_list::{DiffBase, DiffBufferList},
    project_settings::ProjectSettings,
};
use settings::Settings;
use std::{
    any::{Any, TypeId},
    ops::Range,
    sync::Arc,
};
use ui::{Window, prelude::*};
use workspace::{
    ItemNavHistory, SerializableItem, Workspace,
    item::{Item, ItemEvent, SaveOptions},
    searchable::SearchableItemHandle,
};

mod toolbar;

pub use toolbar::StagedDiffToolbar;

pub(crate) struct StagedDiffHunkRenderer;

impl DiffHunkRenderer for StagedDiffHunkRenderer {
    fn render_hunk_controls(
        &self,
        row: u32,
        status: &DiffHunkStatus,
        hunk_range: Range<editor::Anchor>,
        _is_created_file: bool,
        _line_height: Pixels,
        editor: &Entity<Editor>,
        _window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        if !ProjectSettings::get_global(cx)
            .git
            .show_stage_restore_buttons
        {
            return gpui::Empty.into_any_element();
        }
        let hunk_range_for_next = hunk_range.clone();
        let hunk_range_for_prev = hunk_range.clone();
        hunk_controls(
            cx,
            vec![
                stage_toggle_button(false, row, status, hunk_range, editor),
                previous_hunk_button(row, hunk_range_for_prev, editor, cx),
                next_hunk_button(row, hunk_range_for_next, editor, cx),
            ],
        )
    }
}

/// The workspace item for the staged diff. It wraps a single read-only
/// [`DiffMultibuffer`] over [`DiffBase::Staged`] and delegates the [`Item`]
/// surface to it.
pub struct StagedDiff {
    diff: Entity<DiffMultibuffer>,
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    _diff_event_subscription: Subscription,
}

impl StagedDiff {
    #[cfg(test)]
    pub(crate) fn editor(&self, cx: &App) -> Entity<SplittableEditor> {
        self.diff.read(cx).editor().clone()
    }

    pub(crate) fn register(workspace: &mut Workspace, cx: &mut Context<Workspace>) {
        let _ = workspace;
        workspace::register_serializable_item::<Self>(cx);
    }

    pub fn deploy_at(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        let intended_repo = workspace.project().read(cx).active_repository(cx);
        let existing = workspace.items_of_type::<Self>(cx).next();
        let staged_diff = if let Some(existing) = existing {
            workspace.activate_item(&existing, true, true, window, cx);
            existing
        } else {
            let workspace_handle = cx.entity();
            let staged_diff =
                cx.new(|cx| Self::new(workspace.project().clone(), workspace_handle, window, cx));
            workspace.add_item_to_active_pane(
                Box::new(staged_diff.clone()),
                None,
                true,
                window,
                cx,
            );
            staged_diff
        };

        if let Some(intended) = &intended_repo {
            let needs_switch = staged_diff
                .read(cx)
                .diff
                .read(cx)
                .repo(cx)
                .map_or(true, |current| current.entity_id() != intended.entity_id());
            if needs_switch {
                staged_diff.update(cx, |staged_diff, cx| {
                    staged_diff.diff.update(cx, |diff, cx| {
                        diff.set_repo(Some(intended.clone()), cx);
                    });
                });
            }
        }
    }

    pub(crate) fn new(
        project: Entity<Project>,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let git_store = project.read(cx).git_store().clone();
        let branch_diff = cx.new(|cx| DiffBufferList::new(DiffBase::Staged, git_store, None, cx));
        let workspace_handle = workspace.downgrade();
        let diff = cx.new(|cx| {
            DiffMultibuffer::new(
                branch_diff,
                Capability::ReadOnly,
                "No staged changes",
                move |editor, cx| {
                    editor.set_diff_hunk_renderer(Some(Arc::new(StagedDiffHunkRenderer)), cx);
                    editor.rhs_editor().update(cx, |rhs_editor, _cx| {
                        rhs_editor.set_read_only(true);
                        rhs_editor.register_addon(GitPanelAddon {
                            workspace: workspace_handle,
                        });
                    });
                },
                project.clone(),
                workspace.clone(),
                window,
                cx,
            )
        });
        Self::from_diff(diff, project, workspace, cx)
    }

    pub(crate) fn from_diff(
        diff: Entity<DiffMultibuffer>,
        project: Entity<Project>,
        workspace: Entity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let diff_event_subscription = cx.subscribe(&diff, |_, _, event: &EditorEvent, cx| {
            cx.emit(event.clone())
        });

        Self {
            diff,
            project,
            workspace: workspace.downgrade(),
            _diff_event_subscription: diff_event_subscription,
        }
    }

    fn button_states(&self, cx: &App) -> ButtonStates {
        let diff = self.diff.read(cx);
        let editor = diff.editor().read(cx).rhs_editor().clone();
        let editor = editor.read(cx);
        let snapshot = diff.multibuffer().read(cx).snapshot(cx);
        let prev_next = snapshot.diff_hunks().next().is_some();
        let (selection, ranges) = diff.selected_ranges(cx);
        let unstage = editor
            .diff_hunks_in_ranges(&ranges, &snapshot)
            .next()
            .is_some();
        // A file shown whole behind a reason has no hunks; its Unstage
        // button unstages the file.
        let unstage = unstage
            || diff.whole_file_stage_action_at_cursor(cx)
                == Some(crate::diff_multibuffer::WholeFileStageAction::Unstage);
        ButtonStates {
            unstage,
            prev_next,
            selection,
            unstage_all: crate::diff_multibuffer::staging::can_unstage_all(&diff, cx),
        }
    }

    fn unstage_selected_staged_hunks(
        &mut self,
        move_to_next: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.diff.update(cx, |diff, cx| {
            diff.stage_or_unstage_selected_hunks(false, move_to_next, window, cx)
        });
    }
}

struct ButtonStates {
    unstage: bool,
    prev_next: bool,
    selection: bool,
    unstage_all: bool,
}

impl EventEmitter<EditorEvent> for StagedDiff {}

impl Focusable for StagedDiff {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.diff.read(cx).focus_handle(cx)
    }
}

impl Item for StagedDiff {
    type Event = EditorEvent;

    fn to_item_events(event: &EditorEvent, f: &mut dyn FnMut(ItemEvent)) {
        Editor::to_item_events(event, f)
    }

    fn deactivated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.diff
            .update(cx, |diff, cx| diff.deactivated(window, cx));
    }

    fn navigate(
        &mut self,
        data: Arc<dyn Any + Send>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.diff
            .update(cx, |diff, cx| diff.navigate(data, window, cx))
    }

    fn tab_tooltip_text(&self, _: &App) -> Option<SharedString> {
        Some("Staged Changes".into())
    }

    fn tab_content_text(&self, _detail: usize, _cx: &App) -> SharedString {
        "Staged Changes".into()
    }

    fn as_searchable(&self, _: &Entity<Self>, cx: &App) -> Option<Box<dyn SearchableItemHandle>> {
        Some(Box::new(self.diff.read(cx).editor().clone()))
    }

    fn for_each_project_item(
        &self,
        cx: &App,
        f: &mut dyn FnMut(gpui::EntityId, &dyn project::ProjectItem),
    ) {
        self.diff.read(cx).for_each_project_item(cx, f);
    }

    fn active_project_path(&self, cx: &App) -> Option<ProjectPath> {
        self.diff.read(cx).active_project_path(cx)
    }

    fn set_nav_history(
        &mut self,
        nav_history: ItemNavHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.diff
            .update(cx, |diff, cx| diff.set_nav_history(nav_history, cx));
    }

    fn can_split(&self) -> bool {
        true
    }

    fn clone_on_split(
        &self,
        _workspace_id: Option<workspace::WorkspaceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Entity<Self>>>
    where
        Self: Sized,
    {
        let Some(workspace) = self.workspace.upgrade() else {
            return Task::ready(None);
        };
        let project = self.project.clone();
        let repository = self.diff.read(cx).repo(cx);
        let clone = cx.new(|cx| Self::new(project, workspace, window, cx));
        clone.update(cx, |clone, cx| {
            clone
                .diff
                .update(cx, |diff, cx| diff.set_repo(repository, cx));
        });
        Task::ready(Some(clone))
    }

    fn is_dirty(&self, cx: &App) -> bool {
        self.diff.read(cx).is_dirty(cx)
    }

    fn has_conflict(&self, cx: &App) -> bool {
        self.diff.read(cx).has_conflict(cx)
    }

    fn can_save(&self, _: &App) -> bool {
        false
    }

    fn save(
        &mut self,
        _: SaveOptions,
        _: Entity<Project>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn save_as(
        &mut self,
        _: Entity<Project>,
        _: ProjectPath,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Task<Result<()>> {
        unreachable!()
    }

    fn reload(
        &mut self,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.diff
            .update(cx, |diff, cx| diff.reload(project, window, cx))
    }

    fn act_as_type<'a>(
        &'a self,
        type_id: TypeId,
        self_handle: &'a Entity<Self>,
        cx: &'a App,
    ) -> Option<gpui::AnyEntity> {
        if type_id == TypeId::of::<Self>() {
            Some(self_handle.clone().into())
        } else if type_id == TypeId::of::<DiffMultibuffer>() {
            Some(self.diff.clone().into())
        } else if type_id == TypeId::of::<Editor>() {
            Some(
                self.diff
                    .read(cx)
                    .editor()
                    .read(cx)
                    .rhs_editor()
                    .clone()
                    .into(),
            )
        } else if type_id == TypeId::of::<SplittableEditor>() {
            Some(self.diff.read(cx).editor().clone().into())
        } else if type_id == TypeId::of::<DiffBufferList>() {
            Some(self.diff.read(cx).branch_diff().clone().into())
        } else {
            None
        }
    }

    fn added_to_workspace(
        &mut self,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.diff.update(cx, |diff, cx| {
            diff.added_to_workspace(workspace, window, cx)
        });
    }
}

impl SerializableItem for StagedDiff {
    fn serialized_item_kind() -> &'static str {
        "StagedDiff"
    }

    fn cleanup(
        _: workspace::WorkspaceId,
        _: Vec<workspace::ItemId>,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn deserialize(
        project: Entity<Project>,
        workspace: WeakEntity<Workspace>,
        _: workspace::WorkspaceId,
        _: workspace::ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Entity<Self>>> {
        window.spawn(cx, async move |cx| {
            let workspace = workspace.upgrade().context("workspace gone")?;
            cx.update(|window, cx| Ok(cx.new(|cx| Self::new(project, workspace, window, cx))))?
        })
    }

    fn serialize(
        &mut self,
        _: &mut Workspace,
        _: workspace::ItemId,
        _: bool,
        _: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        Some(Task::ready(Ok(())))
    }

    fn should_serialize(&self, _: &Self::Event) -> bool {
        false
    }
}

impl Render for StagedDiff {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.diff.clone()
    }
}

#[cfg(test)]
mod tests {
    use crate::project_diff::{self, ProjectDiff};
    use git::repository::RepoPath;
    use gpui::{Action as _, TestAppContext, VisualTestContext};
    use language::Point;
    use project::{FakeFs, Fs as _};
    use serde_json::json;
    use settings::{DiffViewStyle, SettingsStore};
    use std::path::Path;
    use unindent::Unindent as _;
    use util::{path, rel_path::rel_path};
    use workspace::MultiWorkspace;

    use super::*;

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let store = SettingsStore::test(cx);
            cx.set_global(store);
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.editor.diff_view_style = Some(DiffViewStyle::Unified);
                });
            });
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });
    }

    #[gpui::test]
    async fn test_staged_changes_deploy_as_a_separate_staged_diff_item(cx: &mut TestAppContext) {
        init_test(cx);

        let committed_contents = r#"
            fn main() {
                println!("hello world");
            }
        "#
        .unindent();
        let staged_contents = r#"
            fn main() {
                println!("goodbye world");
            }
        "#
        .unindent();
        let file_contents = r#"
            // print goodbye
            fn main() {
                println!("goodbye world");
            }
        "#
        .unindent();

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "src": {
                    "main.rs": file_contents.clone(),
                }
            }),
        )
        .await;

        fs.set_head_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", committed_contents)],
            "deadbeef",
        );
        fs.set_index_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", staged_contents.clone())],
        );

        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        cx.run_until_parked();

        cx.focus(&workspace);
        cx.update(|window, cx| {
            window.dispatch_action(project_diff::Diff.boxed_clone(), cx);
        });
        cx.run_until_parked();

        let uncommitted_item = workspace.update(cx, |workspace, cx| {
            workspace.active_item_as::<ProjectDiff>(cx).unwrap()
        });

        workspace.update_in(cx, |workspace, window, cx| {
            StagedDiff::deploy_at(workspace, window, cx);
        });
        cx.run_until_parked();

        workspace.update(cx, |workspace, cx| {
            let staged_diff = workspace.active_item_as::<StagedDiff>(cx).unwrap();
            assert_ne!(staged_diff.entity_id(), uncommitted_item.entity_id());
            let staged_item = workspace
                .active_item(cx)
                .unwrap()
                .act_as::<DiffMultibuffer>(cx)
                .unwrap();
            assert_ne!(staged_item.entity_id(), uncommitted_item.entity_id());
            assert_eq!(
                staged_item.read_with(cx, |diff, cx| diff.diff_base(cx).clone()),
                DiffBase::Staged
            );
            assert!(staged_item.read_with(cx, |diff, cx| diff.multibuffer().read(cx).read_only()));
            assert_eq!(workspace.items_of_type::<ProjectDiff>(cx).count(), 1);
            assert_eq!(workspace.items_of_type::<StagedDiff>(cx).count(), 1);

            let active_item = workspace.active_item(cx).unwrap();
            assert!(active_item.act_as::<StagedDiff>(cx).is_some());
            assert!(active_item.act_as::<DiffMultibuffer>(cx).is_some());
            assert_eq!(
                active_item
                    .to_serializable_item_handle(cx)
                    .unwrap()
                    .serialized_item_kind(),
                "StagedDiff"
            );
            assert_eq!(active_item.tab_content_text(0, cx), "Staged Changes");
            assert!(!active_item.can_save(cx));
        });
    }

    #[gpui::test]
    async fn test_toggle_staged_unstages_from_staged_view(cx: &mut TestAppContext) {
        init_test(cx);

        let committed_contents = r#"
            fn main() {
                println!("hello world");
            }
        "#
        .unindent();
        let staged_contents = r#"
            fn main() {
                println!("goodbye world");
            }
        "#
        .unindent();
        let file_contents = r#"
            // print goodbye
            fn main() {
                println!("goodbye world");
            }
        "#
        .unindent();

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "src": {
                    "main.rs": file_contents,
                }
            }),
        )
        .await;
        fs.set_head_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", committed_contents.clone())],
            "deadbeef",
        );
        fs.set_index_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", staged_contents)],
        );
        let repo = fs
            .open_repo(path!("/project/.git").as_ref(), Some("git".as_ref()))
            .unwrap();

        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        cx.run_until_parked();

        workspace.update_in(cx, |workspace, window, cx| {
            StagedDiff::deploy_at(workspace, window, cx);
        });
        cx.run_until_parked();

        let editor = workspace.update(cx, |workspace, cx| {
            let staged_diff = workspace.active_item_as::<StagedDiff>(cx).unwrap();
            let staged_diff = staged_diff.read(cx);
            staged_diff
                .diff
                .read(cx)
                .editor()
                .read(cx)
                .rhs_editor()
                .clone()
        });
        editor.read_with(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            assert_eq!(
                editor
                    .diff_hunks_in_ranges(&[editor::Anchor::Min..editor::Anchor::Max], &snapshot)
                    .count(),
                1
            );
        });

        // Hold back FS events so the first assertions observe the optimistic
        // state rather than a reloaded diff.
        fs.pause_events();

        editor.update_in(cx, |editor, window, cx| {
            editor.change_selections(Default::default(), window, cx, |s| {
                s.select_ranges([Point::new(1, 0)..Point::new(1, 0)]);
            });
        });
        cx.focus(&editor);
        cx.update(|window, cx| {
            window.dispatch_action(git::ToggleStaged.boxed_clone(), cx);
        });
        cx.run_until_parked();

        // The hunk is optimistically suppressed from the staged view, and the
        // index write has landed.
        editor.read_with(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            assert_eq!(
                editor
                    .diff_hunks_in_ranges(&[editor::Anchor::Min..editor::Anchor::Max], &snapshot)
                    .count(),
                0
            );
        });
        assert_eq!(
            repo.load_index_text(RepoPath::from_rel_path(rel_path("src/main.rs")))
                .await
                .unwrap(),
            committed_contents.as_bytes()
        );

        fs.unpause_events_and_flush();
        cx.run_until_parked();

        // Once the write is reconciled, the staged view remains empty.
        editor.read_with(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            assert_eq!(
                editor
                    .diff_hunks_in_ranges(&[editor::Anchor::Min..editor::Anchor::Max], &snapshot)
                    .count(),
                0
            );
        });
    }

    #[gpui::test]
    async fn test_staged_diff_restores_as_staged_diff(cx: &mut TestAppContext) {
        init_test(cx);

        let committed_contents = r#"
            fn main() {
                println!("hello world");
            }
        "#
        .unindent();
        let staged_contents = r#"
            fn main() {
                println!("goodbye world");
            }
        "#
        .unindent();
        let file_contents = r#"
            // print goodbye
            fn main() {
                println!("goodbye world");
            }
        "#
        .unindent();

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "src": {
                    "main.rs": file_contents,
                }
            }),
        )
        .await;

        fs.set_head_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", committed_contents)],
            "deadbeef",
        );
        fs.set_index_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", staged_contents)],
        );

        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |mw, _| mw.workspace().clone());
        cx.run_until_parked();

        let project = workspace.update(cx, |workspace, _| workspace.project().clone());
        let workspace_id = workspace::WorkspaceId::from_i64(1);
        let item_id = 42;

        let restore_task = workspace.update_in(cx, |_workspace, window, cx| {
            <StagedDiff as SerializableItem>::deserialize(
                project.clone(),
                cx.entity().downgrade(),
                workspace_id,
                item_id,
                window,
                cx,
            )
        });
        let restored_staged_diff = restore_task.await.unwrap();

        workspace.update_in(cx, |workspace, window, cx| {
            workspace.add_item_to_active_pane(
                Box::new(restored_staged_diff.clone()),
                None,
                true,
                window,
                cx,
            );
        });
        cx.run_until_parked();

        workspace.update(cx, |workspace, cx| {
            let active_item = workspace.active_item(cx).unwrap();
            assert!(active_item.act_as::<StagedDiff>(cx).is_some());
            assert!(active_item.act_as::<DiffMultibuffer>(cx).is_some());
            assert_eq!(
                active_item
                    .to_serializable_item_handle(cx)
                    .unwrap()
                    .serialized_item_kind(),
                "StagedDiff"
            );
            assert_eq!(active_item.tab_content_text(0, cx), "Staged Changes");
            assert!(!active_item.can_save(cx));
            assert_eq!(workspace.items_of_type::<ProjectDiff>(cx).count(), 0);
            assert_eq!(workspace.items_of_type::<StagedDiff>(cx).count(), 1);
            let diff = active_item.act_as::<DiffMultibuffer>(cx).unwrap();
            assert_eq!(
                diff.read_with(cx, |diff, cx| diff.diff_base(cx).clone()),
                DiffBase::Staged
            );
        });
    }

    #[gpui::test]
    async fn staged_toolbar_shows_narrow_actions_only_for_a_narrow_pane(cx: &mut TestAppContext) {
        use gpui::Pixels;
        use std::{cell::Cell, rc::Rc};

        struct Probe {
            room: Rc<Cell<Pixels>>,
            pane: Entity<workspace::Pane>,
        }

        impl Render for Probe {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().w(self.room.get()).h_full().child(self.pane.clone())
            }
        }

        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/project"), json!({ ".git": {}, "foo.txt": "a\n" }))
            .await;
        fs.set_head_and_index_for_repo(
            Path::new(path!("/project/.git")),
            &[("foo.txt", "a\n".to_string())],
        );
        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace =
            multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
        workspace.update_in(cx, |workspace, window, cx| {
            StagedDiff::deploy_at(workspace, window, cx);
        });
        cx.run_until_parked();
        let pane = workspace.read_with(cx, |workspace, _| workspace.active_pane().clone());
        let toolbar = cx.new_window_entity(|_, cx| StagedDiffToolbar::new(cx));
        let pane_toolbar = pane.read_with(cx, |pane, _| pane.toolbar().clone());
        pane_toolbar.update_in(cx, |pane_toolbar, window, cx| {
            pane_toolbar.add_item(toolbar, window, cx);
        });
        let room = Rc::new(Cell::new(px(420.)));
        let probe = cx.replace_root_view(|_, _| Probe {
            room: room.clone(),
            pane: pane.clone(),
        });
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("staged-diff-more-actions-trigger")
                .is_some()
        );
        assert!(cx.debug_bounds("staged-diff-wide-actions").is_none());

        room.set(px(360.));
        probe.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let more = cx
            .debug_bounds("staged-diff-more-actions-trigger")
            .expect("the rest is behind More Actions");
        assert!(more.right() <= px(360.), "{more:?}");
        assert!(
            cx.debug_bounds("staged-diff-navigation").is_none(),
            "the arrows moved into the menu"
        );

        room.set(px(900.));
        probe.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("staged-diff-wide-actions").is_some());
        assert!(
            cx.debug_bounds("staged-diff-more-actions-trigger")
                .is_none()
        );
    }

    #[gpui::test]
    async fn test_staged_hunk_controls_offer_unstage_only_and_unstage_on_click(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);

        let committed_contents = "fn main() {}\n";
        let staged_contents = "fn main() { println!(); }\n";

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "src": {
                    "main.rs": staged_contents,
                }
            }),
        )
        .await;
        fs.set_head_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", committed_contents.to_string())],
            "deadbeef",
        );
        fs.set_index_for_repo(
            Path::new(path!("/project/.git")),
            &[("src/main.rs", staged_contents.to_string())],
        );
        let repo = fs
            .open_repo(path!("/project/.git").as_ref(), Some("git".as_ref()))
            .unwrap();

        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);

        workspace.update_in(&mut cx, |workspace, window, cx| {
            StagedDiff::deploy_at(workspace, window, cx);
        });
        cx.run_until_parked();
        let editor = workspace.update(&mut cx, |workspace, cx| {
            workspace
                .active_item_as::<StagedDiff>(cx)
                .unwrap()
                .read(cx)
                .editor(cx)
                .read(cx)
                .rhs_editor()
                .clone()
        });
        editor.update_in(&mut cx, |editor, window, cx| {
            editor.focus_handle(cx).focus(window, cx);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([Point::zero()..Point::zero()]);
            });
        });
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();

        let unstage = cx
            .debug_bounds_with_prefix("unstage-hunk-")
            .into_iter()
            .next()
            .map(|(_, bounds)| bounds)
            .expect("the staged hunk offers Unstage");
        assert!(
            cx.debug_bounds_with_prefix("restore-hunk-").is_empty(),
            "the staged hunk offers no Restore"
        );
        assert!(
            cx.debug_bounds_with_prefix("stage-hunk-").is_empty(),
            "the staged hunk offers no Stage"
        );

        cx.simulate_click(unstage.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert_eq!(
            repo.load_index_text(RepoPath::from_rel_path(rel_path("src/main.rs")))
                .await
                .unwrap(),
            committed_contents.as_bytes()
        );
        cx.run_until_parked();
        editor.read_with(&cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            assert_eq!(
                editor
                    .diff_hunks_in_ranges(&[editor::Anchor::Min..editor::Anchor::Max], &snapshot)
                    .count(),
                0
            );
        });
    }
}
