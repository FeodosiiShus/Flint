use super::*;
use anyhow::Context as _;
use util::ResultExt as _;

pub(super) struct DeserializeContext {
    pub(super) project: Entity<Project>,
    pub(super) workspace: WeakEntity<Workspace>,
    pub(super) workspace_id: WorkspaceId,
    pub(super) item_id: ItemId,
}

struct SavedEditorData {
    abs_path: PathBuf,
    contents: Option<String>,
    language: Option<String>,
    saved: SavedFile,
}

pub(super) fn serialize_dirty_buffers(
    buffer_serialization: BufferSerialization,
    closing: bool,
) -> Option<bool> {
    let serialize_dirty_buffers = match buffer_serialization {
        // Always serialize dirty buffers, including for worktree-less windows.
        // This enables hot-exit functionality for empty windows and single files.
        BufferSerialization::All => true,
        BufferSerialization::NonDirtyBuffers => false,
    };

    if closing && !serialize_dirty_buffers {
        return None;
    }
    Some(serialize_dirty_buffers)
}

pub(super) struct SerializedBufferOptions {
    pub(super) serialize_dirty_buffers: bool,
    pub(super) is_dirty: bool,
    pub(super) content_language_detection_enabled: bool,
}

pub(super) fn deserialize_state(
    context: DeserializeContext,
    serialized_editor: SerializedEditor,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<Entity<Editor>>> {
    match serialized_editor {
        SerializedEditor {
            abs_path: None,
            contents: Some(contents),
            language,
            ..
        } => spawn_untitled_editor(context, contents, language, window, cx),
        SerializedEditor {
            abs_path: Some(abs_path),
            contents,
            language,
            saved,
        } => spawn_file_editor(
            context,
            SavedEditorData {
                abs_path,
                contents,
                language,
                saved,
            },
            window,
            cx,
        ),
        SerializedEditor {
            abs_path: None,
            contents: None,
            language,
            ..
        } => spawn_empty_editor(context, language, window, cx),
    }
}

fn spawn_untitled_editor(
    context: DeserializeContext,
    contents: String,
    language: Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<Entity<Editor>>> {
    let project = context.project;
    let item_id = context.item_id;
    let workspace_id = context.workspace_id;
    window.spawn(cx, async move |cx| {
        let buffer = create_untitled_buffer(&project, contents, language, cx).await?;

        cx.update(|window, cx| {
            cx.new(|cx| {
                let mut editor = Editor::for_buffer(buffer, Some(project), window, cx);

                editor.read_metadata_from_db(item_id, workspace_id, window, cx);
                editor
            })
        })
    })
}

fn spawn_empty_editor(
    context: DeserializeContext,
    language: Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<Entity<Editor>>> {
    let project = context.project;
    let item_id = context.item_id;
    let workspace_id = context.workspace_id;
    window.spawn(cx, async move |cx| {
        let buffer = project
            .update(cx, |project, cx| project.create_buffer(None, true, cx))
            .await
            .context("Failed to create buffer")?;
        if language.is_none() {
            buffer.update(cx, |buffer, _| {
                buffer.set_content_language_detection_enabled(true);
            });
        }

        cx.update(|window, cx| {
            cx.new(|cx| {
                let mut editor = Editor::for_buffer(buffer, Some(project), window, cx);

                editor.read_metadata_from_db(item_id, workspace_id, window, cx);
                editor
            })
        })
    })
}

type OpenedBuffer = Option<Task<Result<(Option<project::ProjectEntryId>, Entity<Buffer>)>>>;

fn spawn_file_editor(
    context: DeserializeContext,
    data: SavedEditorData,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<Entity<Editor>>> {
    let opened_buffer = open_project_buffer(&context.project, &data.abs_path, cx);
    window.spawn(cx, async move |cx| {
        open_file_editor(context, data, opened_buffer, cx).await
    })
}

fn open_project_buffer(project: &Entity<Project>, abs_path: &Path, cx: &mut App) -> OpenedBuffer {
    project.update(cx, |project, cx| {
        let (worktree, path) = project.find_worktree(abs_path, cx)?;
        let project_path = ProjectPath {
            worktree_id: worktree.read(cx).id(),
            path,
        };
        Some(project.open_path(project_path, cx))
    })
}

async fn open_file_editor(
    context: DeserializeContext,
    data: SavedEditorData,
    opened_buffer: OpenedBuffer,
    cx: &mut AsyncWindowContext,
) -> Result<Entity<Editor>> {
    let buffer_result = open_buffer_from_state(&context, &data, opened_buffer, cx).await;
    let (buffer, unopened_file) =
        restore_or_replace_buffer(&context, &data, buffer_result, cx).await?;
    let project = context.project;
    let item_id = context.item_id;
    let workspace_id = context.workspace_id;

    cx.update(|window, cx| {
        cx.new(|cx| {
            let mut editor = Editor::for_buffer(buffer, Some(project), window, cx);
            editor.unopened_file = unopened_file;
            editor.read_metadata_from_db(item_id, workspace_id, window, cx);
            editor
        })
    })
}

async fn open_buffer_from_state(
    context: &DeserializeContext,
    data: &SavedEditorData,
    opened_buffer: OpenedBuffer,
    cx: &mut AsyncWindowContext,
) -> Result<Entity<Buffer>> {
    match opened_buffer {
        Some(opened_buffer) => opened_buffer
            .await
            .map(|(_, buffer)| buffer)
            .context("Failed to open path in project"),
        // File is not in any worktree (e.g., opened as a standalone file).
        // Open the buffer directly via the project rather than through
        // workspace.open_abs_path(), which has the side effect of adding
        // the item to a pane. The caller (deserialize_to) will add the
        // returned item to the correct pane.
        None => context
            .project
            .update(cx, |project, cx| {
                project.open_local_buffer(&data.abs_path, cx)
            })
            .await
            .with_context(|| format!("Failed to open buffer for {:?}", data.abs_path)),
    }
}

async fn restore_or_replace_buffer(
    context: &DeserializeContext,
    data: &SavedEditorData,
    buffer_result: Result<Entity<Buffer>>,
    cx: &mut AsyncWindowContext,
) -> Result<(Entity<Buffer>, Option<UnopenedFile>)> {
    match (buffer_result, data.contents.clone()) {
        (Ok(buffer), Some(contents)) => {
            buffer.update(cx, |buffer, cx| {
                restore_serialized_buffer_contents(
                    buffer,
                    contents,
                    data.saved.mtime,
                    data.saved.saved_digest,
                    cx,
                );
            });
            Ok((buffer, None))
        }
        (Err(error), Some(_)) => {
            log::error!("Showing unsaved edits without their file: {error:#}");
            let (buffer, file) = unsaved_buffer_without_file(context, data, error, cx).await?;
            Ok((buffer, Some(file)))
        }
        (buffer, None) => {
            let buffer = buffer?;
            refuse_removed_file(
                &buffer,
                data.abs_path.clone(),
                data.saved.mtime,
                &context.workspace,
                cx,
            )?;
            Ok((buffer, None))
        }
    }
}

async fn unsaved_buffer_without_file(
    context: &DeserializeContext,
    data: &SavedEditorData,
    error: anyhow::Error,
    cx: &mut AsyncWindowContext,
) -> Result<(Entity<Buffer>, UnopenedFile)> {
    let buffer = create_untitled_buffer(
        &context.project,
        data.contents.clone().unwrap_or_default(),
        data.language.clone(),
        cx,
    )
    .await?;
    let file = UnopenedFile {
        abs_path: data.abs_path.clone(),
        mtime: data.saved.mtime,
        saved_digest: data.saved.saved_digest,
    };
    let shown_file = file.clone();
    context
        .workspace
        .update(cx, |workspace, cx| {
            workspace.show_error(
                UnsavedEditsWithoutFile {
                    file: shown_file,
                    error,
                },
                cx,
            )
        })
        .log_err();
    Ok((buffer, file))
}

pub(super) fn absolute_path_for_buffer(
    buffer: &Entity<Buffer>,
    project: &Entity<Project>,
    cx: &App,
) -> Option<PathBuf> {
    buffer.read(cx).file().and_then(|file| {
        let worktree_id = file.worktree_id(cx);
        project
            .read(cx)
            .worktree_for_id(worktree_id, cx)
            .map(|worktree| worktree.read(cx).absolutize(file.path()))
            .or_else(|| {
                let full_path = file.full_path(cx);
                let project_path = project.read(cx).find_project_path(&full_path, cx)?;
                project.read(cx).absolute_path(&project_path, cx)
            })
    })
}

pub(super) fn serialized_buffer_contents(
    snapshot: &language::BufferSnapshot,
    options: &SerializedBufferOptions,
) -> (Option<String>, Option<String>) {
    if options.serialize_dirty_buffers && options.is_dirty {
        let contents = snapshot.text();
        let language = snapshot.language().and_then(|language| {
            if options.content_language_detection_enabled && *language == *PLAIN_TEXT {
                None
            } else {
                Some(language.name().to_string())
            }
        });
        (Some(contents), language)
    } else {
        (None, None)
    }
}
