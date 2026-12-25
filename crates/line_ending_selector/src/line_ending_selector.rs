use editor::Editor;
use gpui::{DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task, WeakEntity, actions};
use language::{Buffer, LineEnding};
use picker::{Picker, PickerDelegate};
use project::Project;
use std::sync::Arc;
use ui::{ListItem, ListItemSpacing, prelude::*};
use workspace::{ModalView, notifications::DetachAndPromptErr as _};

actions!(
    line_ending_selector,
    [
        /// Toggles the line ending selector modal.
        Toggle
    ]
);

pub fn init(cx: &mut App) {
    cx.observe_new(LineEndingSelector::register).detach();
}

pub struct LineEndingSelector {
    picker: Entity<Picker<LineEndingSelectorDelegate>>,
}

impl LineEndingSelector {
    fn register(editor: &mut Editor, _window: Option<&mut Window>, cx: &mut Context<Editor>) {
        let editor_handle = cx.weak_entity();
        editor
            .register_action(move |_: &Toggle, window, cx| {
                Self::toggle(&editor_handle, window, cx);
            })
            .detach();
    }

    fn toggle(editor: &WeakEntity<Editor>, window: &mut Window, cx: &mut App) {
        let Some((workspace, buffer)) = editor
            .update(cx, |editor, cx| {
                Some((editor.workspace()?, editor.active_buffer(cx)?))
            })
            .ok()
            .flatten()
        else {
            return;
        };

        workspace.update(cx, |workspace, cx| {
            let project = workspace.project().clone();
            workspace.toggle_modal(window, cx, move |window, cx| {
                LineEndingSelector::new(buffer, project, window, cx)
            });
        })
    }

    fn new(
        buffer: Entity<Buffer>,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let line_ending = buffer.read(cx).line_ending();
        let delegate =
            LineEndingSelectorDelegate::new(cx.entity().downgrade(), buffer, project, line_ending);
        let picker = cx.new(|cx| Picker::nonsearchable_uniform_list(delegate, window, cx));
        Self { picker }
    }
}

impl Render for LineEndingSelector {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().child(self.picker.clone())
    }
}

impl Focusable for LineEndingSelector {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl EventEmitter<DismissEvent> for LineEndingSelector {}
impl ModalView for LineEndingSelector {}

struct LineEndingSelectorDelegate {
    line_ending_selector: WeakEntity<LineEndingSelector>,
    buffer: Entity<Buffer>,
    project: Entity<Project>,
    line_ending: LineEnding,
    matches: Vec<LineEnding>,
    selected_index: usize,
}

impl LineEndingSelectorDelegate {
    fn new(
        line_ending_selector: WeakEntity<LineEndingSelector>,
        buffer: Entity<Buffer>,
        project: Entity<Project>,
        line_ending: LineEnding,
    ) -> Self {
        Self {
            line_ending_selector,
            buffer,
            project,
            line_ending,
            matches: vec![LineEnding::Unix, LineEnding::Windows],
            selected_index: 0,
        }
    }
}

impl PickerDelegate for LineEndingSelectorDelegate {
    type ListItem = ListItem;

    fn name() -> &'static str {
        "line ending selector"
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Select a line ending…".into()
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        if let Some(line_ending) = self.matches.get(self.selected_index) {
            self.buffer.update(cx, |this, cx| {
                this.set_line_ending(*line_ending, cx);
            });
            // An untitled buffer has nowhere to be written, and saving a conflicting one
            // would silently overwrite the changes made on disk.
            let can_save = {
                let buffer = self.buffer.read(cx);
                buffer.file().is_some() && !buffer.has_conflict()
            };
            if can_save {
                let buffer = self.buffer.clone();
                let project = self.project.clone();
                window.defer(cx, move |window, cx| {
                    project
                        .update(cx, |this, cx| this.save_buffer(buffer, cx))
                        .detach_and_prompt_err("Failed to save", window, cx, |_, _, _| None);
                });
            }
        }
        self.dismissed(window, cx);
    }

    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        self.line_ending_selector
            .update(cx, |_, cx| cx.emit(DismissEvent))
            .ok();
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

    fn update_matches(
        &mut self,
        _query: String,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> gpui::Task<()> {
        return Task::ready(());
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _: &mut Window,
        _: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let line_ending = self.matches.get(ix)?;
        let label = line_ending.label();

        let mut list_item = ListItem::new(ix)
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(selected)
            .child(Label::new(label));

        if &self.line_ending == line_ending {
            list_item = list_item.end_slot(Icon::new(IconName::Check).color(Color::Muted));
        }

        Some(list_item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use project::{FakeFs, Fs as _};
    use std::path::Path;
    use workspace::{AppState, MultiWorkspace, Workspace};

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            AppState::test(cx);
            editor::init(cx);
            super::init(cx);
        });
    }

    async fn open_workspace(
        fs: Arc<FakeFs>,
        cx: &mut TestAppContext,
    ) -> (Entity<Project>, Entity<Workspace>, &mut VisualTestContext) {
        let project = Project::test(fs, [Path::new("/dir")], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace =
            multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
        (project, workspace, cx)
    }

    fn choose_windows_line_ending(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
        choose_line_ending(LineEnding::Windows, workspace, cx);
    }

    fn choose_line_ending(
        line_ending: LineEnding,
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) {
        cx.dispatch_action(Toggle);
        cx.run_until_parked();
        let selector = workspace.update(cx, |workspace, cx| {
            workspace.active_modal::<LineEndingSelector>(cx).unwrap()
        });
        let picker = selector.read_with(cx, |selector, _| selector.picker.clone());
        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.selected_index = picker
                .delegate
                .matches
                .iter()
                .position(|candidate| *candidate == line_ending)
                .unwrap();
            picker.delegate.confirm(false, window, cx);
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn test_line_ending_change_does_not_overwrite_a_conflicting_file(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.create_dir(Path::new("/dir")).await.unwrap();
        fs.insert_file("/dir/a.txt", b"one\n".to_vec()).await;
        let (_project, workspace, cx) = open_workspace(fs.clone(), cx).await;

        let editor = workspace
            .update_in(cx, |workspace, window, cx| {
                workspace.open_abs_path("/dir/a.txt".into(), Default::default(), window, cx)
            })
            .await
            .unwrap()
            .downcast::<Editor>()
            .unwrap();
        editor.update_in(cx, |editor, window, cx| {
            editor.insert("mine ", window, cx);
        });
        fs.insert_file("/dir/a.txt", b"changed on disk\n".to_vec())
            .await;
        cx.run_until_parked();
        let buffer = editor.read_with(cx, |editor, cx| editor.active_buffer(cx).unwrap());
        assert!(buffer.read_with(cx, |buffer, _| buffer.has_conflict()));

        choose_windows_line_ending(&workspace, cx);

        assert_eq!(
            fs.load(Path::new("/dir/a.txt")).await.unwrap(),
            "changed on disk\n"
        );
    }

    #[gpui::test]
    async fn test_choosing_a_line_ending_converts_a_file_that_mixes_them(cx: &mut TestAppContext) {
        init_test(cx);
        for (line_ending, expected) in [
            (LineEnding::Unix, "one\ntwo\nthree\n"),
            (LineEnding::Windows, "one\r\ntwo\r\nthree\r\n"),
        ] {
            let fs = FakeFs::new(cx.executor());
            fs.create_dir(Path::new("/dir")).await.unwrap();
            fs.insert_file("/dir/a.txt", b"one\ntwo\r\nthree\r".to_vec())
                .await;
            let (_project, workspace, cx) = open_workspace(fs.clone(), cx).await;
            workspace
                .update_in(cx, |workspace, window, cx| {
                    workspace.open_abs_path("/dir/a.txt".into(), Default::default(), window, cx)
                })
                .await
                .unwrap();

            choose_line_ending(line_ending, &workspace, cx);

            assert_eq!(fs.load(Path::new("/dir/a.txt")).await.unwrap(), expected);
        }
    }

    #[gpui::test]
    async fn test_line_ending_change_in_an_untitled_buffer(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.create_dir(Path::new("/dir")).await.unwrap();
        let (project, workspace, cx) = open_workspace(fs, cx).await;

        let buffer = project
            .update(cx, |project, cx| project.create_buffer(None, true, cx))
            .await
            .unwrap();
        workspace.update_in(cx, |workspace, window, cx| {
            let editor =
                cx.new(|cx| Editor::for_buffer(buffer.clone(), Some(project.clone()), window, cx));
            workspace.add_item_to_center(Box::new(editor), window, cx);
        });
        cx.run_until_parked();

        choose_windows_line_ending(&workspace, cx);

        assert_eq!(
            buffer.read_with(cx, |buffer, _| buffer.line_ending()),
            LineEnding::Windows
        );
        assert!(
            !cx.has_pending_prompt(),
            "there is no file to save, so nothing should fail: {:?}",
            cx.pending_prompt()
        );
    }
}
