use std::sync::Arc;

use fs::FakeFs;
use gpui::TestAppContext;
use language::{Buffer, DiskState};
use project::Project;
use serde_json::json;
use util::path;
use util::rel_path::rel_path;
use util::test::TempTree;
use workspace::AppState;

use std::ops::Range;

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

#[gpui::test]
fn a_local_image_is_found_from_the_document_the_workspace_or_the_root(cx: &mut TestAppContext) {
    let tree = image_tree();
    let root = tree.path().to_path_buf();
    let docs = root.join("docs");
    for (destination, base, expected) in [
        ("images/pic.png", Some(&docs), Some("docs/images/pic.png")),
        (
            "images/my%20pic.png",
            Some(&docs),
            Some("docs/images/my pic.png"),
        ),
        (
            "images/caf%C3%A9.png",
            Some(&docs),
            Some("docs/images/café.png"),
        ),
        ("images/%ZZ.png", Some(&docs), Some("docs/images/%ZZ.png")),
        (
            "sub/../images/pic.png",
            Some(&docs),
            Some("docs/images/pic.png"),
        ),
        ("../outside.png", Some(&docs), Some("outside.png")),
        ("/rootpic.png", None, Some("rootpic.png")),
        ("\\rootpic.png", Some(&docs), Some("rootpic.png")),
        (
            "/docs/images/pic.png",
            Some(&docs),
            Some("docs/images/pic.png"),
        ),
        ("images/pic.png", None, None),
        ("images/missing.png", Some(&docs), None),
        ("/missing.png", Some(&docs), None),
        ("data:image/png;base64,AAAA", Some(&docs), None),
    ] {
        let resolved = cx.update(|cx| {
            resolve_preview_image(
                destination,
                base.map(PathBuf::as_path),
                Some(&root),
                None,
                None,
                PathStyle::local(),
                cx,
            )
        });
        let path = match resolved {
            Some(ImageSource::Resource(Resource::Path(path))) => Some(path.to_path_buf()),
            None => None,
            Some(_) => panic!("{destination} is not a local file"),
        };
        assert_eq!(
            path,
            expected.map(|expected| root.join(expected)),
            "{destination}"
        );
    }
}

#[gpui::test]
fn without_a_workspace_an_absolute_image_path_is_used_as_it_is(cx: &mut TestAppContext) {
    let tree = image_tree();
    let image = tree.path().join("docs/images/pic.png");
    let destination = image.to_str().expect("a temporary path is unicode");
    let resolved = cx.update(|cx| {
        resolve_preview_image(destination, None, None, None, None, PathStyle::local(), cx)
    });
    assert!(
        matches!(&resolved, Some(ImageSource::Resource(Resource::Path(path))) if **path == *image)
    );
}

#[gpui::test]
fn a_web_image_is_loaded_from_its_address(cx: &mut TestAppContext) {
    for address in [
        "http://example.com/image.png",
        "https://example.com/image.png?v=2#frag",
    ] {
        let resolved = cx.update(|cx| {
            resolve_preview_image(address, None, None, None, None, PathStyle::local(), cx)
        });
        assert!(
            matches!(&resolved, Some(ImageSource::Resource(Resource::Uri(uri))) if uri.to_string() == address),
            "{address}"
        );
    }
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
async fn a_project_image_is_resolved_next_to_the_document_or_from_the_worktree_root(
    cx: &mut TestAppContext,
) {
    let (project, source_path) = local_project(cx).await;
    for (source, destination, workspace_relative, expected) in [
        (
            "docs/readme.md",
            "images/pic.png",
            None,
            Some("docs/images/pic.png"),
        ),
        (
            "docs/readme.md",
            "my images/pic one.png",
            None,
            Some("docs/my images/pic one.png"),
        ),
        ("readme.md", "images/pic.png", None, Some("images/pic.png")),
        ("a/b/c/note.md", "img.png", None, Some("a/b/c/img.png")),
        (
            "docs/readme.md",
            "/assets/logo.png",
            Some("assets/logo.png"),
            Some("assets/logo.png"),
        ),
        (
            "docs/readme.md",
            "/project/src/main.rs",
            None,
            Some("src/main.rs"),
        ),
        ("docs/readme.md", "/other/outside.png", None, None),
    ] {
        let source = ProjectPath {
            worktree_id: source_path.worktree_id,
            path: rel_path(source).into(),
        };
        let resolved = cx.update(|cx| {
            resolve_project_path_for_preview_image(
                destination,
                workspace_relative,
                &source,
                &project,
                cx,
            )
        });
        let expected = expected.map(|expected| ProjectPath {
            worktree_id: source_path.worktree_id,
            path: rel_path(expected).into(),
        });
        assert_eq!(resolved, expected, "{destination} from {source:?}");
    }
}

#[gpui::test]
async fn a_remote_document_knows_its_project_path(cx: &mut TestAppContext) {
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
async fn an_unsaved_document_has_no_path(cx: &mut TestAppContext) {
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
async fn a_task_checkbox_changes_only_its_own_marker(cx: &mut TestAppContext) {
    setup_app(cx);
    let two = "- [ ] first\n- [ ] second\n";
    for (text, range, checked, expected) in [
        ("- [ ] task\n", 2..5, true, "- [x] task\n"),
        ("- [x] task\n", 2..5, false, "- [ ] task\n"),
        ("- [X] task\n", 2..5, false, "- [ ] task\n"),
        ("- [x] task\n", 2..5, true, "- [x] task\n"),
        (two, 14..17, true, "- [ ] first\n- [x] second\n"),
        ("- [?] task\n", 2..5, true, "- [?] task\n"),
        (
            "- [ ] task\n",
            Range { start: 5, end: 2 },
            true,
            "- [ ] task\n",
        ),
        ("- [ ] task\n", 0..100, true, "- [ ] task\n"),
        ("- [ ] task\n", 2..3, true, "- [ ] task\n"),
    ] {
        let buffer = cx.new(|cx| Buffer::local(text, cx));
        let (editor, cx) =
            cx.add_window_view(|window, cx| Editor::for_buffer(buffer, None, window, cx));
        cx.update(|_, cx| apply_checkbox_toggle_to_editor(&editor, range.clone(), checked, cx));
        assert_eq!(
            editor_buffer_text(&editor, cx),
            expected,
            "{text:?} {range:?} {checked}"
        );
    }
}

#[gpui::test]
fn resetting_the_font_size_of_settings_without_a_preview_section_changes_nothing(
    cx: &mut gpui::App,
) {
    let settings_store = settings::SettingsStore::test(cx);
    cx.set_global(settings_store);
    let original = "{\"buffer_font_size\": 14}".to_string();
    let updated = cx
        .global::<settings::SettingsStore>()
        .new_text_for_update(original.clone(), reset_persisted_font_size)
        .unwrap();
    assert_eq!(updated, original);
}

struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui::test]
fn without_a_workspace_a_familiar_link_opens_and_an_unfamiliar_one_asks(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| EmptyView);
    for (address, opened) in [
        ("https://example.com/page", Some("https://example.com/page")),
        ("docs/my%20file.md", Some("docs/my%20file.md")),
        ("x-app://run", Some("docs/my%20file.md")),
    ] {
        cx.update(|window, cx| {
            open_preview_url(
                SharedString::from(address),
                None,
                None,
                WeakEntity::new_invalid(),
                None,
                window,
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(), opened, "{address}");
    }
    assert!(cx.has_pending_prompt(), "the user is asked");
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
    for width in [400., 800.] {
        let (page, text) = draw_page(width, cx);
        assert_eq!(page.size.width, px(width), "{width}");
        assert_eq!(page.left(), px(0.), "{width}");
        assert_eq!(text.left() - page.left(), px(16.), "{width}");
        assert_eq!(text.size.width, px(width - 32.), "{width}");
    }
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
    assert_eq!(placeholder.size.width, px(408.), "it spans the page");
}
