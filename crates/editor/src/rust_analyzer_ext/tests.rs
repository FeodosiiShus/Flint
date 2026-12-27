//! Where "Open Docs" leads, with the addresses rust-analyzer answers with.

use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use gpui::TestAppContext;
use language::{FakeLspAdapter, rust_lang};
use project::{
    FakeFs, Project,
    lsp_store::lsp_ext_command::{DocsUrls, LspOpenDocs},
};
use serde_json::json;
use util::path;
use workspace::{MultiWorkspace, OpenOptions};

use crate::{Editor, actions::OpenDocs, editor_tests::init_test};

/// Has rust-analyzer answer with `urls` and runs "Open Docs".
async fn open_docs_answered_with(
    urls: DocsUrls,
    cx: &mut TestAppContext,
) -> gpui::VisualTestContext {
    init_test(cx, |_| {});
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/a"), json!({ "first.rs": "fn main() {}" }))
        .await;
    let project = Project::test(fs, [path!("/a").as_ref()], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let mut servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "rust-analyzer",
            ..FakeLspAdapter::default()
        },
    );
    let editor = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_abs_path(
                PathBuf::from(path!("/a/first.rs")),
                OpenOptions::default(),
                window,
                cx,
            )
        })
        .await
        .expect("the file opens")
        .downcast::<Editor>()
        .expect("it is an editor");
    let server = servers.next().await.expect("the server starts");
    let urls = serde_json::to_value(urls).expect("the answer can be sent");
    server.set_request_handler::<LspOpenDocs, _, _>(move |_, _| {
        let urls = urls.clone();
        async move { Ok(serde_json::from_value(urls)?) }
    });
    cx.run_until_parked();

    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(OpenDocs);
    cx.run_until_parked();
    cx.clone()
}

fn file_address(path: &Path) -> String {
    format!("file://{}", path.display())
}

#[cfg(unix)]
#[gpui::test]
async fn the_local_page_opens_at_its_anchor(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let page = directory.path().join("page.html");
    std::fs::write(&page, "<html></html>").expect("the page can be written");
    let page = std::fs::canonicalize(page).expect("the page is there");

    let cx = open_docs_answered_with(
        DocsUrls {
            local: Some(format!("{}#method.new", file_address(&page))),
            web: Some("https://docs.rs/page".to_string()),
        },
        cx,
    )
    .await;

    assert_eq!(
        cx.opened_url(),
        Some(format!("{}#method.new", file_address(&page)))
    );
}

#[cfg(unix)]
#[gpui::test]
async fn an_address_from_the_server_cannot_have_a_file_run(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let program = directory.path().join("x.command");
    std::fs::write(&program, "#!/bin/sh\n").expect("the program can be written");

    let cx = open_docs_answered_with(
        DocsUrls {
            local: None,
            web: Some(file_address(&program)),
        },
        cx,
    )
    .await;

    assert_eq!(cx.opened_url(), None);
}
