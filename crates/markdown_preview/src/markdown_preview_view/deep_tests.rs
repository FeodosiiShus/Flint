use std::path::Path;
use std::sync::Arc;

use fs::FakeFs;
use gpui::TestAppContext;
use language::{Buffer, DiskState};
use markdown::{MarkdownFont, MarkdownStyle};
use project::Project;
use serde_json::json;
use util::path;
use util::rel_path::rel_path;
use util::test::TempTree;
use workspace::AppState;

use super::*;

fn setup_app(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(db::AppDatabase::test_new());
        let _state = AppState::test(cx);
        editor::init(cx);
        crate::init(cx);
    });
}

fn image_tree() -> TempTree {
    TempTree::new(json!({
        "docs": {
            "images": {"pic.png": "x", "my pic.png": "x", "café.png": "x", "%ZZ.png": "x"},
            "%ZZ.png": "x",
            "café.png": "x",
            "sub": {}
        },
        "rootpic.png": "x",
        "outside.png": "x"
    }))
}

#[track_caller]
fn assert_preview_path(resolved: Option<ImageSource>, expected: &Path) {
    match resolved {
        Some(ImageSource::Resource(Resource::Path(path))) => {
            assert_eq!(path.as_ref(), expected)
        }
        _ => panic!("expected preview image to resolve to path {expected:?}"),
    }
}

#[track_caller]
fn assert_preview_uri(resolved: Option<ImageSource>, expected: &str) {
    match resolved {
        Some(ImageSource::Resource(Resource::Uri(uri))) => {
            assert_eq!(uri.to_string(), expected)
        }
        _ => panic!("expected preview image to resolve to uri {expected:?}"),
    }
}

macro_rules! image_path_case {
    ($name:ident, $dest:expr, $expected:expr) => {
        #[gpui::test]
        fn $name(cx: &mut gpui::TestAppContext) {
            let tree = image_tree();
            let root = tree.path().to_path_buf();
            let result = cx.update(|cx| {
                resolve_preview_image(
                    $dest,
                    Some(&root.join("docs")),
                    Some(&root),
                    None,
                    None,
                    PathStyle::local(),
                    cx,
                )
            });
            assert_preview_path(result, &root.join($expected));
        }
    };
}

image_path_case!(image_relative_path, "images/pic.png", "docs/images/pic.png");
image_path_case!(
    image_relative_decoded_space,
    "images/my%20pic.png",
    "docs/images/my pic.png"
);
image_path_case!(
    image_relative_decoded_unicode,
    "images/caf%C3%A9.png",
    "docs/images/café.png"
);
image_path_case!(image_relative_raw_unicode, "café.png", "docs/café.png");
image_path_case!(
    image_relative_invalid_encoding_falls_back,
    "%ZZ.png",
    "docs/%ZZ.png"
);
image_path_case!(
    image_relative_invalid_encoding_in_subdir_falls_back,
    "images/%ZZ.png",
    "docs/images/%ZZ.png"
);
image_path_case!(
    image_workspace_relative_slash,
    "/rootpic.png",
    "rootpic.png"
);
image_path_case!(
    image_workspace_relative_backslash,
    "\\rootpic.png",
    "rootpic.png"
);
image_path_case!(
    image_workspace_relative_nested,
    "/docs/images/pic.png",
    "docs/images/pic.png"
);

#[gpui::test]
fn image_http_url_resolves_to_uri(cx: &mut TestAppContext) {
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "http://example.com/image.png",
            None,
            None,
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_uri(resolved, "http://example.com/image.png");
}

#[gpui::test]
fn image_https_url_resolves_to_uri_with_query(cx: &mut TestAppContext) {
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "https://example.com/image.png?v=2#frag",
            None,
            None,
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_uri(resolved, "https://example.com/image.png?v=2#frag");
}

#[gpui::test]
fn image_data_url_returns_none(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "data:image/png;base64,AAAA",
            Some(&root.join("docs")),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert!(resolved.is_none());
}

#[gpui::test]
fn image_missing_relative_file_returns_none(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "images/missing.png",
            Some(&root.join("docs")),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert!(resolved.is_none());
}

#[gpui::test]
fn image_missing_workspace_file_returns_none(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "/missing.png",
            Some(&root.join("docs")),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert!(resolved.is_none());
}

#[gpui::test]
fn image_relative_requires_base_directory(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "images/pic.png",
            None,
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert!(resolved.is_none());
}

#[gpui::test]
fn image_workspace_relative_works_without_base_directory(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "/rootpic.png",
            None,
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_path(resolved, &root.join("rootpic.png"));
}

#[gpui::test]
fn image_absolute_path_works_without_directories(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let absolute = root.join("docs/images/pic.png");
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            absolute.to_str().unwrap(),
            None,
            None,
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_path(resolved, &absolute);
}

#[gpui::test]
fn image_absolute_missing_path_returns_none(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let absolute = root.join("docs/images/missing.png");
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            absolute.to_str().unwrap(),
            Some(&root),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert!(resolved.is_none());
}

#[gpui::test]
fn image_relative_subdirectory_path(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "sub/../images/pic.png",
            Some(&root.join("docs")),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_path(resolved, &root.join("docs/images/pic.png"));
}

#[gpui::test]
fn image_workspace_relative_does_not_use_base_directory(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "/docs/images/pic.png",
            Some(&root.join("docs")),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_path(resolved, &root.join("docs/images/pic.png"));
}

#[gpui::test]
fn image_relative_path_with_parent_segment(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let resolved = cx.update(|cx| {
        resolve_preview_image(
            "../outside.png",
            Some(&root.join("docs")),
            Some(&root),
            None,
            None,
            PathStyle::local(),
            cx,
        )
    });
    assert_preview_path(resolved, &root.join("outside.png"));
}

async fn local_project(cx: &mut TestAppContext) -> (Entity<Project>, ProjectPath) {
    setup_app(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/project"),
        json!({
            "docs": {"readme.md": ""},
            "src": {"main.rs": ""},
            "readme.md": ""
        }),
    )
    .await;
    let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
    let worktree_id = project.read_with(cx, |project, cx| {
        project.worktrees(cx).next().unwrap().read(cx).id()
    });
    let source_path = ProjectPath {
        worktree_id,
        path: rel_path("docs/readme.md").into(),
    };
    (project, source_path)
}

#[gpui::test]
async fn project_image_path_relative_to_source(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image("images/pic.png", None, &source_path, &project, cx)
    });
    assert_eq!(
        resolved,
        Some(ProjectPath {
            worktree_id: source_path.worktree_id,
            path: rel_path("docs/images/pic.png").into(),
        })
    );
}

#[gpui::test]
async fn project_image_path_nested_relative(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image("a/b/c.png", None, &source_path, &project, cx)
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("docs/a/b/c.png").into())
    );
}

#[gpui::test]
async fn project_image_path_workspace_relative(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "/assets/logo.png",
            Some("assets/logo.png"),
            &source_path,
            &project,
            cx,
        )
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("assets/logo.png").into())
    );
}

#[gpui::test]
async fn project_image_path_workspace_relative_nested(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "images/root.png",
            Some("images/root.png"),
            &source_path,
            &project,
            cx,
        )
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("images/root.png").into())
    );
}

#[gpui::test]
async fn project_image_path_absolute_inside_worktree(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "/project/src/main.rs",
            None,
            &source_path,
            &project,
            cx,
        )
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("src/main.rs").into())
    );
}

#[gpui::test]
async fn project_image_path_absolute_outside_worktree_is_none(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "/other/outside.png",
            None,
            &source_path,
            &project,
            cx,
        )
    });
    assert!(resolved.is_none());
}

#[gpui::test]
async fn project_image_path_from_root_source(cx: &mut TestAppContext) {
    let (project, mut source_path) = local_project(cx).await;
    source_path.path = rel_path("readme.md").into();
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image("images/pic.png", None, &source_path, &project, cx)
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("images/pic.png").into())
    );
}

#[gpui::test]
async fn project_image_path_from_deep_source(cx: &mut TestAppContext) {
    let (project, mut source_path) = local_project(cx).await;
    source_path.path = rel_path("a/b/c/note.md").into();
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image("img.png", None, &source_path, &project, cx)
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("a/b/c/img.png").into())
    );
}

#[gpui::test]
async fn project_image_path_with_spaces(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "my images/pic one.png",
            None,
            &source_path,
            &project,
            cx,
        )
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("docs/my images/pic one.png").into())
    );
}

#[gpui::test]
async fn project_image_path_preserves_worktree_id(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx
        .update(|cx| {
            resolve_project_path_for_preview_image("x.png", None, &source_path, &project, cx)
        })
        .expect("path resolves");
    assert_eq!(resolved.worktree_id, source_path.worktree_id);
}

#[gpui::test]
async fn project_image_path_workspace_relative_overrides_source_dir(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "docs/pic.png",
            Some("docs/pic.png"),
            &source_path,
            &project,
            cx,
        )
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("docs/pic.png").into())
    );
}

#[gpui::test]
async fn project_image_path_workspace_relative_deep(cx: &mut TestAppContext) {
    let (project, source_path) = local_project(cx).await;
    let resolved = cx.update(|cx| {
        resolve_project_path_for_preview_image(
            "a/b/c.png",
            Some("a/b/c.png"),
            &source_path,
            &project,
            cx,
        )
    });
    assert_eq!(
        resolved.map(|path| path.path),
        Some(rel_path("a/b/c.png").into())
    );
}

#[gpui::test]
async fn source_path_derives_remote_file_path(cx: &mut TestAppContext) {
    setup_app(cx);
    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let worktree = project.update(cx, |project, cx| {
        project.add_test_remote_worktree("/remote/project", cx)
    });
    let file: Arc<dyn language::File> = Arc::new(project::File {
        worktree,
        path: rel_path("docs/readme.md").into(),
        disk_state: DiskState::New,
        entry_id: None,
        is_local: false,
        is_private: false,
    });
    let buffer = cx.new(|cx| {
        let mut buffer = Buffer::local("# readme\n", cx);
        buffer.file_updated(file, cx);
        buffer
    });
    let (editor, cx) =
        cx.add_window_view(|window, cx| Editor::for_buffer(buffer, Some(project), window, cx));
    let path = editor.read_with(cx, |editor, cx| source_path(editor, cx));
    assert_eq!(path, Some(PathBuf::from("/remote/project/docs/readme.md")));
}

#[gpui::test]
async fn source_path_derives_remote_nested_file_path(cx: &mut TestAppContext) {
    setup_app(cx);
    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let worktree = project.update(cx, |project, cx| {
        project.add_test_remote_worktree("/remote/workspace", cx)
    });
    let file: Arc<dyn language::File> = Arc::new(project::File {
        worktree,
        path: rel_path("a/b/c/note.md").into(),
        disk_state: DiskState::New,
        entry_id: None,
        is_local: false,
        is_private: false,
    });
    let buffer = cx.new(|cx| {
        let mut buffer = Buffer::local("note\n", cx);
        buffer.file_updated(file, cx);
        buffer
    });
    let (editor, cx) =
        cx.add_window_view(|window, cx| Editor::for_buffer(buffer, Some(project), window, cx));
    let path = editor.read_with(cx, |editor, cx| source_path(editor, cx));
    assert_eq!(path, Some(PathBuf::from("/remote/workspace/a/b/c/note.md")));
}

#[gpui::test]
async fn source_project_path_derives_remote_project_path(cx: &mut TestAppContext) {
    setup_app(cx);
    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let worktree = project.update(cx, |project, cx| {
        project.add_test_remote_worktree("/remote/project", cx)
    });
    let expected_worktree_id = worktree.read_with(cx, |worktree, _| worktree.id());
    let file: Arc<dyn language::File> = Arc::new(project::File {
        worktree,
        path: rel_path("docs/readme.md").into(),
        disk_state: DiskState::New,
        entry_id: None,
        is_local: false,
        is_private: false,
    });
    let buffer = cx.new(|cx| {
        let mut buffer = Buffer::local("readme\n", cx);
        buffer.file_updated(file, cx);
        buffer
    });
    let (editor, cx) =
        cx.add_window_view(|window, cx| Editor::for_buffer(buffer, Some(project), window, cx));
    let path = editor.read_with(cx, |editor, cx| source_project_path(editor, cx));
    assert_eq!(
        path,
        Some(ProjectPath {
            worktree_id: expected_worktree_id,
            path: rel_path("docs/readme.md").into(),
        })
    );
}

#[gpui::test]
async fn source_project_path_derives_root_file(cx: &mut TestAppContext) {
    setup_app(cx);
    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let worktree = project.update(cx, |project, cx| {
        project.add_test_remote_worktree("/remote/project", cx)
    });
    let expected_worktree_id = worktree.read_with(cx, |worktree, _| worktree.id());
    let file: Arc<dyn language::File> = Arc::new(project::File {
        worktree,
        path: rel_path("readme.md").into(),
        disk_state: DiskState::New,
        entry_id: None,
        is_local: false,
        is_private: false,
    });
    let buffer = cx.new(|cx| {
        let mut buffer = Buffer::local("readme\n", cx);
        buffer.file_updated(file, cx);
        buffer
    });
    let (editor, cx) =
        cx.add_window_view(|window, cx| Editor::for_buffer(buffer, Some(project), window, cx));
    let path = editor.read_with(cx, |editor, cx| source_project_path(editor, cx));
    assert_eq!(
        path,
        Some(ProjectPath {
            worktree_id: expected_worktree_id,
            path: rel_path("readme.md").into(),
        })
    );
}

#[gpui::test]
async fn source_path_is_none_for_unsaved_buffer(cx: &mut TestAppContext) {
    setup_app(cx);
    let buffer = cx.new(|cx| Buffer::local("unsaved\n", cx));
    let (editor, cx) =
        cx.add_window_view(|window, cx| Editor::for_buffer(buffer, None, window, cx));
    let path = editor.read_with(cx, |editor, cx| source_path(editor, cx));
    assert_eq!(path, None);
}

fn checkbox_editor<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Editor>, &'a mut gpui::VisualTestContext) {
    setup_app(cx);
    let buffer = cx.new(|cx| Buffer::local(text, cx));
    cx.add_window_view(|window, cx| Editor::for_buffer(buffer, None, window, cx))
}

fn editor_buffer_text(editor: &Entity<Editor>, cx: &mut gpui::VisualTestContext) -> String {
    cx.update(|_, cx| {
        editor.read_with(cx, |editor, cx| {
            editor
                .buffer()
                .read(cx)
                .as_singleton()
                .unwrap()
                .read(cx)
                .text()
        })
    })
}

#[gpui::test]
async fn checkbox_unchecked_becomes_checked(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [ ] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..5, true, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [x] task\n");
}

#[gpui::test]
async fn checkbox_checked_becomes_unchecked(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [x] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..5, false, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [ ] task\n");
}

#[gpui::test]
async fn checkbox_uppercase_checked_becomes_unchecked(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [X] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..5, false, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [ ] task\n");
}

#[gpui::test]
async fn checkbox_invalid_marker_unchanged(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [?] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..5, true, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [?] task\n");
}

#[gpui::test]
async fn checkbox_reversed_range_unchanged(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [ ] task\n", cx);
    let range = std::ops::Range { start: 5, end: 2 };
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, range, true, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [ ] task\n");
}

#[gpui::test]
async fn checkbox_out_of_bounds_range_unchanged(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [ ] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 0..100, true, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [ ] task\n");
}

#[gpui::test]
async fn checkbox_short_range_unchanged(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [ ] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..3, true, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [ ] task\n");
}

#[gpui::test]
async fn checkbox_second_line_toggled_only(cx: &mut TestAppContext) {
    let text = "- [ ] first\n- [ ] second\n";
    let (editor, cx) = checkbox_editor(text, cx);
    let start = text.rfind("[ ]").unwrap();
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, start..start + 3, true, cx));
    assert_eq!(
        editor_buffer_text(&editor, cx),
        "- [ ] first\n- [x] second\n"
    );
}

#[gpui::test]
async fn checkbox_already_checked_unchanged_when_checking(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [x] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..5, true, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [x] task\n");
}

#[gpui::test]
async fn checkbox_already_unchecked_unchanged_when_unchecking(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("- [ ] task\n", cx);
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, 2..5, false, cx));
    assert_eq!(editor_buffer_text(&editor, cx), "- [ ] task\n");
}

#[gpui::test]
async fn checkbox_preserves_surrounding_text(cx: &mut TestAppContext) {
    let text = "before\n- [ ] middle\n  indented [ ] tail\n";
    let (editor, cx) = checkbox_editor(text, cx);
    let start = text.find("[ ]").unwrap();
    cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, start..start + 3, true, cx));
    assert_eq!(
        editor_buffer_text(&editor, cx),
        "before\n- [x] middle\n  indented [ ] tail\n"
    );
}

#[gpui::test]
fn reset_font_size_removes_font_size_keeps_font_family(cx: &mut gpui::App) {
    let settings_store = settings::SettingsStore::test(cx);
    cx.set_global(settings_store);
    let updated = cx
        .global::<settings::SettingsStore>()
        .new_text_for_update(
            r#"{"markdown_preview":{"font_size":18,"code_font_family":"Menlo"}}"#.into(),
            reset_persisted_font_size,
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&updated).unwrap(),
        json!({"markdown_preview": {"code_font_family": "Menlo"}})
    );
}

#[gpui::test]
fn reset_font_size_keeps_unrelated_settings(cx: &mut gpui::App) {
    let settings_store = settings::SettingsStore::test(cx);
    cx.set_global(settings_store);
    let original =
        "{\"buffer_font_size\": 14, \"markdown_preview\": {\"font_size\": 20}}".to_string();
    let updated = cx
        .global::<settings::SettingsStore>()
        .new_text_for_update(original, reset_persisted_font_size)
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&updated).unwrap();
    assert_eq!(value["buffer_font_size"], 14);
    assert!(value["markdown_preview"].get("font_size").is_none());
}

#[gpui::test]
fn reset_font_size_without_markdown_preview_is_noop(cx: &mut gpui::App) {
    let settings_store = settings::SettingsStore::test(cx);
    cx.set_global(settings_store);
    let original = "{\"buffer_font_size\": 14}".to_string();
    let updated = cx
        .global::<settings::SettingsStore>()
        .new_text_for_update(original.clone(), reset_persisted_font_size)
        .unwrap();
    assert_eq!(updated, original);
}

#[gpui::test]
fn reset_font_size_preserves_other_markdown_preview_fields(cx: &mut gpui::App) {
    let settings_store = settings::SettingsStore::test(cx);
    cx.set_global(settings_store);
    let updated = cx
        .global::<settings::SettingsStore>()
        .new_text_for_update(
            r#"{"markdown_preview":{"font_size":16,"code_font_family":"Fira Code","font_family":"Inter"}}"#.into(),
            reset_persisted_font_size,
        )
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&updated).unwrap();
    assert_eq!(value["markdown_preview"]["code_font_family"], "Fira Code");
    assert_eq!(value["markdown_preview"]["font_family"], "Inter");
    assert!(value["markdown_preview"].get("font_size").is_none());
}

#[gpui::test]
fn reset_font_size_when_already_absent_is_noop(cx: &mut gpui::App) {
    let settings_store = settings::SettingsStore::test(cx);
    cx.set_global(settings_store);
    let updated = cx
        .global::<settings::SettingsStore>()
        .new_text_for_update(
            r#"{"markdown_preview":{"code_font_family":"Menlo"}}"#.into(),
            reset_persisted_font_size,
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&updated).unwrap(),
        json!({"markdown_preview": {"code_font_family": "Menlo"}})
    );
}

#[gpui::test]
fn open_preview_url_without_workspace_opens_external_url(cx: &mut TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    cx.update(|window, cx| {
        open_preview_url(
            SharedString::from("https://example.com/page"),
            None,
            None,
            WeakEntity::new_invalid(),
            None,
            window,
            cx,
        );
    });
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/page"));
}

#[gpui::test]
fn open_preview_url_without_workspace_opens_tel_url(cx: &mut TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    cx.update(|window, cx| {
        open_preview_url(
            SharedString::from("tel:123456"),
            Some(SharedString::from("ignored")),
            Some(PathBuf::from("/tmp")),
            WeakEntity::new_invalid(),
            None,
            window,
            cx,
        );
    });
    assert_eq!(cx.opened_url().as_deref(), Some("tel:123456"));
}

#[gpui::test]
fn open_preview_url_without_workspace_opens_decoded_path(cx: &mut TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    cx.update(|window, cx| {
        open_preview_url(
            SharedString::from("docs/my%20file.md"),
            None,
            None,
            WeakEntity::new_invalid(),
            None,
            window,
            cx,
        );
    });
    assert_eq!(cx.opened_url().as_deref(), Some("docs/my%20file.md"));
}

#[gpui::test]
fn open_preview_url_without_workspace_asks_about_an_unfamiliar_address(cx: &mut TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    cx.update(|window, cx| {
        open_preview_url(
            SharedString::from("x-app://run"),
            None,
            None,
            WeakEntity::new_invalid(),
            None,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(cx.opened_url(), None);
    assert!(cx.has_pending_prompt(), "the user is asked");
}

#[gpui::test]
async fn handle_url_click_fragment_only_with_invalid_preview_is_safe(cx: &mut TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    cx.update(|window, cx| {
        handle_url_click(
            SharedString::from("#heading"),
            &WeakEntity::new_invalid(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
async fn handle_url_click_relative_path_with_invalid_preview_is_safe(cx: &mut TestAppContext) {
    struct TestWindow;
    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| TestWindow);
    cx.update(|window, cx| {
        handle_url_click(
            SharedString::from("guide.md#section"),
            &WeakEntity::new_invalid(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(cx.opened_url(), None);
}

/// Draws the preview of a short document in a tab `width` wide, and returns where its page and
/// the text on it are.
fn draw_page(width: f32, cx: &mut TestAppContext) -> (gpui::Bounds<Pixels>, gpui::Bounds<Pixels>) {
    let (editor, cx) = checkbox_editor("# Title\n\nSome text.\n", cx);
    let preview = cx.update(|window, cx| {
        editor.update(cx, |editor, cx| MarkdownPreview::new(editor, window, cx))
    });
    cx.run_until_parked();
    cx.draw(
        gpui::point(px(0.), px(0.)),
        gpui::size(px(width), px(600.)),
        |_, _| preview.clone().into_any_element(),
    );
    (
        cx.debug_bounds("markdown-preview-page")
            .expect("the page is drawn"),
        cx.debug_bounds("markdown-preview-text")
            .expect("the text is drawn"),
    )
}

#[gpui::test]
async fn a_wide_tab_reads_in_a_centred_column(cx: &mut TestAppContext) {
    let (page, text) = draw_page(1200., cx);
    assert_eq!(page.size.width, px(784.));
    assert_eq!(page.left(), px(208.), "as much room on each side");
    assert_eq!(text.left() - page.left(), px(32.));
    assert_eq!(text.size.width, px(720.));
}

#[gpui::test]
async fn a_narrow_tab_keeps_small_margins(cx: &mut TestAppContext) {
    let (page, text) = draw_page(400., cx);
    assert_eq!(page.size.width, px(400.));
    assert_eq!(text.left() - page.left(), px(16.));
    assert_eq!(text.size.width, px(368.));
}

#[gpui::test]
async fn a_pane_narrower_than_816_fills_the_whole_width(cx: &mut TestAppContext) {
    let (page, text) = draw_page(800., cx);
    assert_eq!(page.size.width, px(800.));
    assert_eq!(page.left(), px(0.));
    assert_eq!(text.left() - page.left(), px(16.));
    assert_eq!(text.size.width, px(768.));
}

#[gpui::test]
async fn an_empty_preview_shows_the_placeholder(cx: &mut TestAppContext) {
    let (editor, cx) = checkbox_editor("", cx);
    let preview = cx.update(|window, cx| {
        editor.update(cx, |editor, cx| MarkdownPreview::new(editor, window, cx))
    });
    cx.run_until_parked();
    cx.draw(
        gpui::point(px(0.), px(0.)),
        gpui::size(px(440.), px(600.)),
        |_, _| preview.clone().into_any_element(),
    );
    let placeholder = cx
        .debug_bounds("markdown-preview-empty")
        .expect("the empty page says there is no text");
    assert_eq!(placeholder.size.width, px(408.));
    assert_eq!(placeholder.size.height, px(23.));
}

#[gpui::test]
async fn preview_style_uses_reading_measures(cx: &mut TestAppContext) {
    let (_editor, cx) = checkbox_editor("text", cx);
    let style = cx.update(|window, cx| {
        crate::reading_page::style(MarkdownStyle::themed(MarkdownFont::Preview, window, cx), cx)
    });
    assert_eq!(style.paragraph_spacing, px(12.));
    assert_eq!(style.paragraph_line_height, gpui::relative(23. / 15.));
    assert_eq!(style.table_cell_padding, point(px(12.), px(8.)));
    assert_eq!(
        style.heading.margin.top,
        Some(gpui::Length::Definite(px(24.).into()))
    );
    assert_eq!(
        style.heading.margin.bottom,
        Some(gpui::Length::Definite(px(8.).into()))
    );
    assert_eq!(style.heading_border_color, None);
    assert_eq!(style.inline_code_outset, px(5.));
    assert!(style.code_block.background.is_some());
    assert_eq!(
        style.code_block.text.font_size,
        Some(gpui::AbsoluteLength::Rems(gpui::rems(13. / 15.)))
    );
    assert_eq!(
        style.code_block.text.line_height,
        Some(gpui::relative(22. / 13.))
    );
    let reading = style.reading.expect("preview uses the reading style");
    assert_eq!(reading.list_indent, px(0.));
    assert_eq!(reading.list_item_spacing, px(6.));
    assert_eq!(reading.list_marker_width, px(24.));
    assert_eq!(reading.table.corner_radius, px(8.));
    assert_eq!(reading.table.max_cell_width, Some(px(120.)));
    assert_eq!(reading.block_quote.padding, px(12.));
    assert_eq!(reading.block_quote.margin, px(16.));
    assert_eq!(reading.image_spacing, px(16.));
    assert_eq!(reading.rule_spacing, px(24.));
    assert_eq!(reading.large_heading_spacing, px(28.));
    assert_eq!(reading.code_spacing, px(16.));
    assert_eq!(reading.inline_code_padding, px(6.));
    assert_eq!(reading.inline_code_height, px(20.));
}
