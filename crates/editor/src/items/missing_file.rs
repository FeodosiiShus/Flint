use gpui::SharedString;
use workspace::workspace_error::{ErrorAction, ErrorSeverity, WorkspaceError};

use super::UnopenedFile;

pub(super) struct UnsavedEditsWithoutFile {
    pub(super) file: UnopenedFile,
    pub(super) error: anyhow::Error,
}

impl WorkspaceError for UnsavedEditsWithoutFile {
    fn primary_message(&self) -> SharedString {
        format!("Could not open {}", self.file.name()).into()
    }

    fn secondary_message(&self) -> Option<SharedString> {
        Some(
            format!(
                "{}: {}\nYour unsaved edits are in a tab without a file. Save it to choose where \
                 they go.",
                self.file.abs_path.display(),
                self.error.root_cause()
            )
            .into(),
        )
    }

    fn primary_action(&self) -> ErrorAction {
        ErrorAction::dismiss()
    }

    fn severity(&self) -> ErrorSeverity {
        ErrorSeverity::Error
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use fs::MTime;
    use gpui::TestAppContext;
    use project::{FakeFs, Project};
    use util::path;
    use workspace::{ItemId, MultiWorkspace, item::SerializableItem as _};

    use crate::{
        Editor,
        editor_tests::init_test,
        persistence::{EditorDb, SerializedEditor},
    };

    #[gpui::test]
    async fn a_removed_file_is_not_restored_as_an_empty_one(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/project"), serde_json::json!({}))
            .await;
        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = multi_workspace.read_with(cx, |multi, _| multi.workspace().clone());
        let database = cx.update(|_, cx| workspace::WorkspaceDb::global(cx));
        let editor_database = cx.update(|_, cx| EditorDb::global(cx));
        let workspace_id = database.next_id().await.expect("a new workspace id");
        let item_id = 1234 as ItemId;
        // A modification time without contents: a saved file without unsaved edits.
        editor_database
            .save_serialized_editor(
                item_id,
                workspace_id,
                SerializedEditor {
                    abs_path: Some(PathBuf::from(path!("/project/gone.txt"))),
                    contents: None,
                    language: None,
                    mtime: Some(MTime::from_seconds_and_nanos(100, 0)),
                    saved_digest: None,
                },
            )
            .await
            .expect("the editor is stored");

        let restored = workspace
            .update_in(cx, |workspace, window, cx| {
                Editor::deserialize(
                    project.clone(),
                    workspace.weak_handle(),
                    workspace_id,
                    item_id,
                    window,
                    cx,
                )
            })
            .await;

        assert!(
            restored.is_err(),
            "an empty tab was restored for a removed file"
        );
    }
}
