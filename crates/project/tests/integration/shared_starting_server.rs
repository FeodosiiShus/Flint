use std::sync::Arc;

use fs::FakeFs;
use futures::{FutureExt as _, StreamExt};
use language::{Buffer, FakeLspAdapter, rust_lang};
use lsp::Uri;
use parking_lot::Mutex;
use project::Project;
use serde_json::json;
use util::path;

use crate::init_test;

fn workspace_folder_capabilities() -> lsp::ServerCapabilities {
    lsp::ServerCapabilities {
        workspace: Some(lsp::WorkspaceServerCapabilities {
            workspace_folders: Some(lsp::WorkspaceFoldersServerCapabilities {
                supported: Some(true),
                change_notifications: Some(lsp::OneOf::Left(true)),
            }),
            file_operations: None,
        }),
        ..lsp::ServerCapabilities::default()
    }
}

fn running_server_ids(
    project: &gpui::Entity<Project>,
    buffer: &gpui::Entity<Buffer>,
    cx: &mut gpui::TestAppContext,
) -> Vec<lsp::LanguageServerId> {
    project.update(cx, |project, cx| {
        project.lsp_store().update(cx, |lsp_store, cx| {
            buffer.update(cx, |buffer, cx| {
                lsp_store
                    .running_language_servers_for_local_buffer(buffer, cx)
                    .map(|(_, server)| server.server_id())
                    .collect()
            })
        })
    })
}

#[gpui::test]
async fn test_closing_starting_folder_keeps_shared_server_for_other_folder(
    cx: &mut gpui::TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": { "main.rs": "fn main() {}" },
            "api": { "lib.rs": "pub fn api() {}" },
        }),
    )
    .await;

    let project = Project::test(
        fs,
        [
            path!("/projects/web").as_ref(),
            path!("/projects/api").as_ref(),
        ],
        cx,
    )
    .await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());

    // Hold the first `initialize` until the test releases it, so the server is
    // still starting while the second folder joins it and the first closes.
    let (release_tx, release_rx) = futures::channel::oneshot::channel::<()>();
    let release_initialize = Arc::new(Mutex::new(Some(release_tx)));
    let release_rx = Arc::new(parking_lot::Mutex::new(Some(release_rx)));
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            capabilities: workspace_folder_capabilities(),
            initializer: Some(Box::new({
                let release_rx = release_rx.clone();
                move |fake_server| {
                    let release_rx = release_rx.clone();
                    fake_server.set_request_handler::<lsp::request::Initialize, _, _>(
                        move |_, _| {
                            let release = release_rx.lock().take();
                            async move {
                                if let Some(release) = release {
                                    release.await.ok();
                                }
                                Ok(lsp::InitializeResult::default())
                            }
                        },
                    );
                }
            })),
            ..FakeLspAdapter::default()
        },
    );

    let (web_buffer, _web_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/web/main.rs"), cx)
        })
        .await
        .unwrap();
    let fake_server = fake_servers.next().await.unwrap();
    cx.run_until_parked();
    assert!(
        running_server_ids(&project, &web_buffer, cx).is_empty(),
        "the server is still starting"
    );

    let (api_buffer, _api_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/api/lib.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    assert!(
        fake_servers.next().now_or_never().is_none(),
        "the second folder joins the still-starting server instead of starting another"
    );

    let web_worktree_id =
        web_buffer.read_with(cx, |buffer, cx| buffer.file().unwrap().worktree_id(cx));
    project.update(cx, |project, cx| {
        project.remove_worktree(web_worktree_id, cx);
    });
    cx.run_until_parked();

    release_initialize
        .lock()
        .take()
        .expect("the starting server is waiting on the gate")
        .send(())
        .ok();
    cx.run_until_parked();

    let api_servers = running_server_ids(&project, &api_buffer, cx);
    assert_eq!(
        api_servers.len(),
        1,
        "startup finishing inserts the server for the folder that kept it"
    );
    assert_eq!(
        fake_server.server.workspace_folders(),
        [Uri::from_file_path(path!("/projects/api")).unwrap()]
            .into_iter()
            .collect(),
        "the closed folder's folder is not a workspace folder of the shared server"
    );
}
