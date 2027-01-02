#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3210 lines")
)]
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use ::language::{
    Buffer, CodeLabel, DiagnosticSourceKind, FakeLspAdapter, HighlightId, LocalFile, rust_lang,
};
use fs::{FakeFs, Fs};
use futures::{FutureExt, StreamExt};
use gpui::{Entity, TestAppContext, UpdateGlobal as _};
use lsp::{LanguageServerId, LanguageServerName, Uri};
use parking_lot::Mutex;
use project::{
    DiagnosticSummary, Event, Project,
    lsp_store::{
        log_store::{TestRpcLogHeaderState, TestRpcRequestTracker},
        *,
    },
};
use serde_json::json;
use settings::{ScanSymlinksSetting, SettingsStore};
use unindent::Unindent;
use util::{path, rel_path::rel_path};
use {collections::HashMap, server_activation as language};

use crate::init_test;

#[gpui::test]
async fn test_diagnostic_batches_skip_paths_without_worktrees(cx: &mut TestAppContext) {
    init_test(cx);

    for skipped_index in 0..=2 {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/dir"), json!({ "a.rs": "one", "b.rs": "two" }))
            .await;
        let project = Project::test(fs, [Path::new(path!("/dir"))], cx).await;
        let lsp_store = project.read_with(cx, |project, _| project.lsp_store());
        let buffer_a = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/dir/a.rs"), cx)
            })
            .await
            .unwrap();
        let worktree_id =
            buffer_a.read_with(cx, |buffer, cx| buffer.file().unwrap().worktree_id(cx));
        let server_id = LanguageServerId(0);

        for message in [Some("error"), None] {
            cx.run_until_parked();
            project.read_with(cx, |project, cx| {
                assert_eq!(
                    project.get_open_buffer(&(worktree_id, rel_path("b.rs")).into(), cx),
                    None
                );
            });
            let mut events = cx.events(&project);
            let mut paths = vec![path!("/dir/a.rs"), path!("/dir/b.rs")];
            paths.insert(skipped_index, path!("/outside.rs"));
            let updates = paths
                .into_iter()
                .map(|path| DocumentDiagnosticsUpdate {
                    diagnostics: lsp::PublishDiagnosticsParams {
                        uri: Uri::from_file_path(path).unwrap(),
                        version: None,
                        diagnostics: message
                            .into_iter()
                            .map(|message| lsp::Diagnostic {
                                range: lsp::Range::new(
                                    lsp::Position::new(0, 0),
                                    lsp::Position::new(0, 3),
                                ),
                                severity: Some(lsp::DiagnosticSeverity::ERROR),
                                message: lsp::DiagnosticMessage::from(message),
                                ..lsp::Diagnostic::default()
                            })
                            .collect(),
                    },
                    result_id: None,
                    registration_id: None,
                    server_id,
                    disk_based_sources: Cow::Borrowed(&[]),
                })
                .collect();
            lsp_store.update(cx, |lsp_store, cx| {
                lsp_store
                    .merge_lsp_diagnostics(
                        DiagnosticSourceKind::Pushed,
                        updates,
                        |_, _, _| false,
                        cx,
                    )
                    .unwrap();
            });
            cx.run_until_parked();

            project.read_with(cx, |project, cx| {
                assert_eq!(
                    project.diagnostic_summary(false, cx),
                    DiagnosticSummary {
                        error_count: if message.is_some() { 2 } else { 0 },
                        warning_count: 0,
                    },
                    "skipped update at index {skipped_index}, message {message:?}"
                );
            });
            let diagnostic_events = std::iter::from_fn(|| events.next().now_or_never().flatten())
                .filter_map(|event| match event {
                    Event::DiagnosticsUpdated {
                        language_server_id,
                        paths,
                    } => Some((language_server_id, paths)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                diagnostic_events,
                vec![(
                    server_id,
                    vec![
                        (worktree_id, rel_path("a.rs")).into(),
                        (worktree_id, rel_path("b.rs")).into(),
                    ],
                )],
                "skipped update at index {skipped_index}, message {message:?}"
            );

            let buffer_b = project
                .update(cx, |project, cx| {
                    project.open_local_buffer(path!("/dir/b.rs"), cx)
                })
                .await
                .unwrap();
            for buffer in [&buffer_a, &buffer_b] {
                buffer.read_with(cx, |buffer, _| {
                    assert_eq!(
                        buffer
                            .buffer_diagnostics(Some(server_id))
                            .iter()
                            .map(|entry| entry.diagnostic.message.to_string())
                            .collect::<Vec<_>>(),
                        message.into_iter().collect::<Vec<_>>()
                    );
                });
            }
        }
    }
}

#[gpui::test]
async fn test_removing_invisible_worktree_cleans_reused_lsp_bookkeeping(cx: &mut TestAppContext) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/the-root"), json!({ "main.rs": "fn main() {}" }))
        .await;
    fs.insert_tree(
        path!("/the-registry"),
        json!({ "dep": { "src": { "dep.rs": "pub fn dep() {}" } } }),
    )
    .await;

    let project = Project::test(fs, [path!("/the-root").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let mut fake_servers = language_registry.register_fake_lsp("Rust", FakeLspAdapter::default());

    let (_visible_buffer, _visible_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/the-root/main.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();

    let server_id = project.read_with(cx, |project, cx| {
        project
            .lsp_store()
            .read(cx)
            .language_server_statuses()
            .next()
            .unwrap()
            .0
    });
    let external_buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/the-registry/dep/src/dep.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    let invisible_worktree_id =
        external_buffer.read_with(cx, |buffer, cx| buffer.file().unwrap().worktree_id(cx));
    project.read_with(cx, |project, cx| {
        let worktree = project.worktree_for_id(invisible_worktree_id, cx).unwrap();
        assert!(!worktree.read(cx).is_visible());
        assert!(
            project
                .lsp_store()
                .read(cx)
                .has_language_server_seed_for_worktree(invisible_worktree_id)
        );
    });

    project.update(cx, |project, cx| {
        project.remove_worktree(invisible_worktree_id, cx);
    });
    cx.run_until_parked();

    project.read_with(cx, |project, cx| {
        let lsp_store = project.lsp_store();
        let lsp_store = lsp_store.read(cx);
        assert!(
            lsp_store
                .language_server_statuses()
                .any(|(status_server_id, _)| status_server_id == server_id)
        );
        assert!(!lsp_store.has_language_server_seed_for_worktree(invisible_worktree_id));
    });
}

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
    project: &Entity<Project>,
    buffer: &Entity<Buffer>,
    cx: &mut TestAppContext,
) -> Vec<LanguageServerId> {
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
async fn test_folders_of_a_window_share_one_language_server(cx: &mut TestAppContext) {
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
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            capabilities: workspace_folder_capabilities(),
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

    let (api_buffer, _api_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/api/lib.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert!(
        fake_servers.next().now_or_never().is_none(),
        "the second folder reuses the first folder's server instead of starting another"
    );
    let web_servers = running_server_ids(&project, &web_buffer, cx);
    assert_eq!(web_servers.len(), 1);
    assert_eq!(
        running_server_ids(&project, &api_buffer, cx),
        web_servers,
        "both folders' files are served by one server"
    );
    assert_eq!(
        fake_server.server.workspace_folders(),
        [
            Uri::from_file_path(path!("/projects/api")).unwrap(),
            Uri::from_file_path(path!("/projects/web")).unwrap(),
        ]
        .into_iter()
        .collect(),
        "each folder is a workspace folder of the shared server"
    );

    let web_worktree_id =
        web_buffer.read_with(cx, |buffer, cx| buffer.file().unwrap().worktree_id(cx));
    project.update(cx, |project, cx| {
        project.remove_worktree(web_worktree_id, cx);
    });
    cx.run_until_parked();

    assert_eq!(
        running_server_ids(&project, &api_buffer, cx),
        web_servers,
        "removing the folder that started the server keeps it for the other folder"
    );
    assert_eq!(
        fake_server.server.workspace_folders(),
        [Uri::from_file_path(path!("/projects/api")).unwrap()]
            .into_iter()
            .collect(),
        "the removed folder leaves the shared server's workspace folders"
    );
}

#[gpui::test]
async fn test_folders_with_different_server_settings_keep_their_own_servers(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": { "main.rs": "fn main() {}" },
            "api": {
                ".zed": {
                    "settings.json": r#"{ "lsp": { "the-fake-server": { "initialization_options": { "api": true } } } }"#
                },
                "lib.rs": "pub fn api() {}",
            },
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
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-fake-server",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let (web_buffer, _web_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/web/main.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();
    let (api_buffer, _api_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/api/lib.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();

    let web_servers = running_server_ids(&project, &web_buffer, cx);
    let api_servers = running_server_ids(&project, &api_buffer, cx);
    assert_eq!(web_servers.len(), 1);
    assert_eq!(api_servers.len(), 1);
    assert_ne!(
        web_servers, api_servers,
        "a folder that starts the server with other options gets a server of its own"
    );
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
async fn open_in_two_folders_after_the_first_server_runs(
    adapter: FakeLspAdapter,
    cx: &mut TestAppContext,
) -> (Vec<LanguageServerId>, Vec<LanguageServerId>, usize) {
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
    let mut fake_servers = language_registry.register_fake_lsp("Rust", adapter);

    let (web_buffer, _web_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/web/main.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();
    let (api_buffer, _api_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/api/lib.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();

    let mut started_servers = 1;
    while fake_servers.next().now_or_never().flatten().is_some() {
        started_servers += 1;
    }
    (
        running_server_ids(&project, &web_buffer, cx),
        running_server_ids(&project, &api_buffer, cx),
        started_servers,
    )
}

#[gpui::test]
async fn test_a_running_server_without_workspace_folders_is_shared_only_if_it_finds_projects_itself(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let (web_servers, api_servers, started_servers) =
        open_in_two_folders_after_the_first_server_runs(FakeLspAdapter::default(), cx).await;
    assert_eq!(
        started_servers, 2,
        "a server that cannot take another workspace folder would never learn about the second folder"
    );
    assert_ne!(web_servers, api_servers);

    let (web_servers, api_servers, started_servers) =
        open_in_two_folders_after_the_first_server_runs(
            FakeLspAdapter {
                finds_projects_from_open_files: true,
                ..FakeLspAdapter::default()
            },
            cx,
        )
        .await;
    assert_eq!(
        started_servers, 1,
        "a server that finds each file's project itself, like tsgo, serves both folders"
    );
    assert_eq!(web_servers.len(), 1);
    assert_eq!(web_servers, api_servers);
}

#[gpui::test]
async fn test_a_shared_server_serves_only_the_folders_its_activation_rule_matches(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": { ".linterrc": "", "main.rs": "fn main() {}" },
            "docs": { "notes.rs": "fn notes() {}" },
            "api": { ".linterrc": "", "lib.rs": "pub fn api() {}" },
        }),
    )
    .await;
    let project = Project::test(
        fs,
        [
            path!("/projects/web").as_ref(),
            path!("/projects/docs").as_ref(),
            path!("/projects/api").as_ref(),
        ],
        cx,
    )
    .await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_activation(
        LanguageServerName::new_static("the-linter"),
        language::ServerActivationRule::new(&["**/.linterrc"], &[]),
    );
    let mut linters = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-linter",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let mut buffers = Vec::new();
    for path in [
        path!("/projects/web/main.rs"),
        path!("/projects/docs/notes.rs"),
        path!("/projects/api/lib.rs"),
    ] {
        let (buffer, handle) = project
            .update(cx, |project, cx| {
                project.open_local_buffer_with_lsp(path, cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
        buffers.push((buffer, handle));
    }
    let linter = linters.next().await.unwrap();
    cx.run_until_parked();
    assert!(
        linters.next().now_or_never().is_none(),
        "one linter serves every folder that configures it"
    );

    let web_servers = running_server_ids(&project, &buffers[0].0, cx);
    assert_eq!(web_servers.len(), 1);
    assert!(
        running_server_ids(&project, &buffers[1].0, cx).is_empty(),
        "a folder without the linter's configuration is not linted by the shared linter"
    );
    assert_eq!(running_server_ids(&project, &buffers[2].0, cx), web_servers);
    assert_eq!(
        linter.server.workspace_folders(),
        [
            Uri::from_file_path(path!("/projects/api")).unwrap(),
            Uri::from_file_path(path!("/projects/web")).unwrap(),
        ]
        .into_iter()
        .collect(),
    );
}

#[gpui::test]
async fn test_shared_server_receives_one_configuration_refresh_not_one_per_worktree(
    cx: &mut TestAppContext,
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
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-fake-server",
            capabilities: workspace_folder_capabilities(),
            finds_projects_from_open_files: true,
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
    let (api_buffer, _api_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/api/lib.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert!(
        fake_servers.next().now_or_never().is_none(),
        "the second worktree should join the running server instead of starting another one"
    );
    assert_eq!(
        running_server_ids(&project, &web_buffer, cx),
        running_server_ids(&project, &api_buffer, cx),
    );

    let did_change_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    fake_server.handle_notification::<lsp::notification::DidChangeConfiguration, _>({
        let did_change_count = did_change_count.clone();
        move |_, _| {
            did_change_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    cx.run_until_parked();
    did_change_count.store(0, std::sync::atomic::Ordering::SeqCst);

    cx.update(|cx| {
        SettingsStore::update_global(cx, |settings, cx| {
            settings.update_user_settings(cx, |settings| {
                settings.project.lsp.0.insert(
                    "the-fake-server".into(),
                    settings::LspSettings {
                        settings: Some(json!({ "foo": true })),
                        ..Default::default()
                    },
                );
            });
        })
    });
    cx.run_until_parked();

    assert_eq!(
        did_change_count.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "a shared server should receive one workspace/didChangeConfiguration refresh, not one per worktree seed"
    );
}

#[gpui::test]
async fn test_single_worktree_server_receives_one_configuration_refresh(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": { "main.rs": "fn main() {}" },
        }),
    )
    .await;
    let project = Project::test(fs, [path!("/projects/web").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-fake-server",
            ..FakeLspAdapter::default()
        },
    );

    let (_buffer, _handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/web/main.rs"), cx)
        })
        .await
        .unwrap();
    let fake_server = fake_servers.next().await.unwrap();
    cx.run_until_parked();

    let did_change_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    fake_server.handle_notification::<lsp::notification::DidChangeConfiguration, _>({
        let did_change_count = did_change_count.clone();
        move |_, _| {
            did_change_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    cx.run_until_parked();
    did_change_count.store(0, std::sync::atomic::Ordering::SeqCst);

    cx.update(|cx| {
        SettingsStore::update_global(cx, |settings, cx| {
            settings.update_user_settings(cx, |settings| {
                settings.project.lsp.0.insert(
                    "the-fake-server".into(),
                    settings::LspSettings {
                        settings: Some(json!({ "foo": true })),
                        ..Default::default()
                    },
                );
            });
        })
    });
    cx.run_until_parked();

    assert_eq!(
        did_change_count.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "a single-worktree server should still receive one workspace/didChangeConfiguration refresh"
    );
}

#[gpui::test]
async fn test_folders_share_a_server_only_with_the_same_project_version(cx: &mut TestAppContext) {
    init_test(cx);

    let typescript = |version: &str| json!({ "typescript": { "package.json": format!(r#"{{ "version": "{version}" }}"#) } });
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": { "node_modules": typescript("7.0.1"), "main.rs": "fn main() {}" },
            "admin": { "node_modules": typescript("7.0.1"), "main.rs": "fn main() {}" },
            "legacy": { "node_modules": typescript("7.1.0"), "main.rs": "fn main() {}" },
        }),
    )
    .await;
    let project = Project::test(
        fs,
        [
            path!("/projects/web").as_ref(),
            path!("/projects/admin").as_ref(),
            path!("/projects/legacy").as_ref(),
        ],
        cx,
    )
    .await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_project_packages(
        LanguageServerName::new_static("the-type-checker"),
        &["typescript"],
    );
    let mut type_checkers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-type-checker",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let mut server_ids = Vec::new();
    let mut handles = Vec::new();
    for path in [
        path!("/projects/web/main.rs"),
        path!("/projects/admin/main.rs"),
        path!("/projects/legacy/main.rs"),
    ] {
        let (buffer, handle) = project
            .update(cx, |project, cx| {
                project.open_local_buffer_with_lsp(path, cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
        server_ids.push(running_server_ids(&project, &buffer, cx));
        handles.push(handle);
    }
    let mut started_servers = 0;
    while type_checkers.next().now_or_never().flatten().is_some() {
        started_servers += 1;
    }

    assert_eq!(server_ids[0].len(), 1);
    assert_eq!(
        server_ids[1], server_ids[0],
        "folders on the same TypeScript share one type checker"
    );
    assert_eq!(server_ids[2].len(), 1);
    assert_ne!(
        server_ids[2], server_ids[0],
        "a folder on another TypeScript version gets a type checker of its own"
    );
    assert_eq!(started_servers, 2);
}

#[gpui::test]
async fn test_changing_a_folders_package_version_restarts_its_server(cx: &mut TestAppContext) {
    init_test(cx);

    let typescript = |version: &str| json!({ "typescript": { "package.json": format!(r#"{{ "version": "{version}" }}"#) } });
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": {
                "package.json": r#"{ "name": "web" }"#,
                "node_modules": typescript("7.0.1"),
                "main.rs": "fn main() {}",
            },
            "admin": {
                "package.json": r#"{ "name": "admin" }"#,
                "node_modules": typescript("7.0.1"),
                "main.rs": "fn main() {}",
            },
        }),
    )
    .await;
    let project = Project::test(
        fs.clone(),
        [
            path!("/projects/web").as_ref(),
            path!("/projects/admin").as_ref(),
        ],
        cx,
    )
    .await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_project_packages(
        LanguageServerName::new_static("the-type-checker"),
        &["typescript"],
    );
    let mut type_checkers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-type-checker",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let (web_buffer, _web_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/web/main.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let (admin_buffer, _admin_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/admin/main.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();

    let web_servers = running_server_ids(&project, &web_buffer, cx);
    assert_eq!(web_servers.len(), 1);
    assert_eq!(running_server_ids(&project, &admin_buffer, cx), web_servers);
    let shared_server = type_checkers.next().await.unwrap();
    cx.run_until_parked();
    assert!(type_checkers.next().now_or_never().is_none());

    fs.save(
        path!("/projects/web/node_modules/typescript/package.json").as_ref(),
        &r#"{ "version": "7.1.0" }"#.into(),
        Default::default(),
    )
    .await
    .unwrap();
    fs.save(
        path!("/projects/web/package.json").as_ref(),
        &r#"{ "name": "web", "version": "1.0.0" }"#.into(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();

    let new_server = type_checkers.next().await.unwrap();
    cx.run_until_parked();

    let new_web_servers = running_server_ids(&project, &web_buffer, cx);
    assert_eq!(new_web_servers.len(), 1);
    assert_ne!(
        new_web_servers, web_servers,
        "the folder whose TypeScript version changed gets a fresh server"
    );
    assert_eq!(
        running_server_ids(&project, &admin_buffer, cx),
        web_servers,
        "the folder on the old TypeScript keeps its server"
    );
    assert_eq!(
        shared_server.server.workspace_folders(),
        [Uri::from_file_path(path!("/projects/admin")).unwrap()]
            .into_iter()
            .collect()
    );
    assert_eq!(
        new_server.server.workspace_folders(),
        [Uri::from_file_path(path!("/projects/web")).unwrap()]
            .into_iter()
            .collect()
    );
    assert!(type_checkers.next().now_or_never().is_none());
}

async fn insert_linked_worktree(
    fs: &FakeFs,
    repo_root: &str,
    worktree_root: &str,
    mut repo_tree: serde_json::Value,
    mut worktree_tree: serde_json::Value,
) {
    repo_tree
        .as_object_mut()
        .expect("repository fixture should be an object")
        .insert(
            ".git".to_string(),
            json!({
                "worktrees": {
                    "feature": {
                        "commondir": "../..",
                        "HEAD": "ref: refs/heads/feature",
                        "gitdir": format!("{worktree_root}/.git"),
                    },
                },
            }),
        );
    worktree_tree
        .as_object_mut()
        .expect("worktree fixture should be an object")
        .insert(
            ".git".to_string(),
            json!(format!("gitdir: {repo_root}/.git/worktrees/feature")),
        );
    fs.insert_tree(repo_root, repo_tree).await;
    fs.insert_tree(worktree_root, worktree_tree).await;
}

#[gpui::test]
async fn test_linked_worktree_folders_of_a_project_share_the_repository_server(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let typescript = |version: &str| json!({ "typescript": { "package.json": format!(r#"{{ "version": "{version}" }}"#) } });
    let fs = FakeFs::new(cx.executor());
    insert_linked_worktree(
        &fs,
        "/repos/app",
        "/worktrees/feature",
        json!({
            "node_modules": typescript("7.0.1"),
            "package.json": r#"{ "name": "app" }"#,
            "src": { "main.rs": "fn main() {}" },
        }),
        json!({
            "package.json": r#"{ "name": "feature" }"#,
            "src": { "main.rs": "fn main() {}" },
            "packages": { "web": { "src": { "main.rs": "fn main() {}" } } },
        }),
    )
    .await;

    let project = Project::test(
        fs.clone(),
        [
            path!("/repos/app").as_ref(),
            path!("/worktrees/feature").as_ref(),
        ],
        cx,
    )
    .await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_project_fit(
        LanguageServerName::new_static("the-type-checker"),
        Arc::new(InstalledPackageFit {
            package: "typescript",
            pins_version: true,
            probes: std::sync::atomic::AtomicUsize::new(0),
        }),
    );
    let mut type_checkers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-type-checker",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let (repo_buffer, _repo_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/repos/app/src/main.rs"), cx)
        })
        .await
        .unwrap();
    let shared_server = type_checkers.next().await.unwrap();
    cx.run_until_parked();

    let (worktree_buffer, _worktree_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/worktrees/feature/src/main.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert!(
        type_checkers.next().now_or_never().is_none(),
        "the worktree reuses the repository folder's server instead of starting another"
    );
    let repo_servers = running_server_ids(&project, &repo_buffer, cx);
    assert_eq!(repo_servers.len(), 1);
    assert_eq!(
        running_server_ids(&project, &worktree_buffer, cx),
        repo_servers,
        "the worktree and the repository are served by one type checker"
    );
    assert_eq!(
        shared_server.server.workspace_folders(),
        [
            Uri::from_file_path(path!("/repos/app")).unwrap(),
            Uri::from_file_path(path!("/worktrees/feature")).unwrap(),
        ]
        .into_iter()
        .collect()
    );

    fs.save(
        path!("/worktrees/feature/node_modules/typescript/package.json").as_ref(),
        &r#"{ "version": "7.1.0" }"#.into(),
        Default::default(),
    )
    .await
    .unwrap();
    fs.save(
        path!("/worktrees/feature/package.json").as_ref(),
        &r#"{ "name": "feature", "version": "1.0.0" }"#.into(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();

    let new_server = type_checkers.next().await.unwrap();
    cx.run_until_parked();

    let new_worktree_servers = running_server_ids(&project, &worktree_buffer, cx);
    assert_eq!(new_worktree_servers.len(), 1);
    assert_ne!(
        new_worktree_servers, repo_servers,
        "the worktree whose TypeScript version changed gets a fresh server"
    );
    assert_eq!(
        running_server_ids(&project, &repo_buffer, cx),
        repo_servers,
        "the repository folder keeps its server"
    );
    assert_eq!(
        shared_server.server.workspace_folders(),
        [Uri::from_file_path(path!("/repos/app")).unwrap()]
            .into_iter()
            .collect()
    );
    assert_eq!(
        new_server.server.workspace_folders(),
        [Uri::from_file_path(path!("/worktrees/feature")).unwrap()]
            .into_iter()
            .collect()
    );
    assert!(type_checkers.next().now_or_never().is_none());
}

#[gpui::test]
async fn test_a_linked_worktree_project_gets_the_repository_linter_server(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_linked_worktree(
        &fs,
        "/repos/app",
        "/worktrees/feature",
        json!({
            "node_modules": {
                "oxlint": { "package.json": r#"{ "name": "oxlint", "version": "1.20.0" }"# },
            },
            "package.json": r#"{ "name": "app" }"#,
        }),
        json!({
            ".linterrc": "",
            "package.json": r#"{ "name": "feature" }"#,
            "src": { "main.rs": "fn main() {}" },
        }),
    )
    .await;

    let project = Project::test(fs, [path!("/worktrees/feature").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_activation(
        LanguageServerName::new_static("the-linter"),
        language::ServerActivationRule::new(&["**/.linterrc"], &[]),
    );
    language_registry.register_server_project_fit(
        LanguageServerName::new_static("the-linter"),
        Arc::new(InstalledPackageFit {
            package: "oxlint",
            pins_version: true,
            probes: std::sync::atomic::AtomicUsize::new(0),
        }),
    );
    let mut linters = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-linter",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let (buffer, _handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/worktrees/feature/src/main.rs"), cx)
        })
        .await
        .unwrap();
    linters.next().await.unwrap();
    cx.run_until_parked();

    assert!(
        !running_server_ids(&project, &buffer, cx).is_empty(),
        "a worktree project tab starts the linter installed in its repository"
    );
}

#[gpui::test]
async fn test_folders_under_a_repository_share_its_installed_linter(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/repos/app"),
        json!({
            ".git": {},
            "package.json": r#"{ "name": "app" }"#,
            "node_modules": {
                "oxlint": { "package.json": r#"{ "name": "oxlint", "version": "1.20.0" }"# },
            },
            "packages": {
                "web": { ".linterrc": "", "src": { "main.rs": "fn main() {}" } },
                "api": { ".linterrc": "", "src": { "main.rs": "pub fn api() {}" } },
            },
        }),
    )
    .await;

    let project = Project::test(
        fs,
        [
            path!("/repos/app/packages/web").as_ref(),
            path!("/repos/app/packages/api").as_ref(),
        ],
        cx,
    )
    .await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_activation(
        LanguageServerName::new_static("the-linter"),
        language::ServerActivationRule::new(&["**/.linterrc"], &[]),
    );
    language_registry.register_server_project_fit(
        LanguageServerName::new_static("the-linter"),
        Arc::new(InstalledPackageFit {
            package: "oxlint",
            pins_version: true,
            probes: std::sync::atomic::AtomicUsize::new(0),
        }),
    );
    let mut linters = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-linter",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    );

    let (web_buffer, _web_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/repos/app/packages/web/src/main.rs"), cx)
        })
        .await
        .unwrap();
    let linter = linters.next().await.unwrap();
    cx.run_until_parked();

    let (api_buffer, _api_handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/repos/app/packages/api/src/main.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert!(
        linters.next().now_or_never().is_none(),
        "the second package reuses the first package's linter"
    );
    let web_servers = running_server_ids(&project, &web_buffer, cx);
    assert_eq!(web_servers.len(), 1);
    assert_eq!(
        running_server_ids(&project, &api_buffer, cx),
        web_servers,
        "both packages are linted by the repository's linter"
    );
    assert_eq!(
        linter.server.workspace_folders(),
        [
            Uri::from_file_path(path!("/repos/app/packages/api")).unwrap(),
            Uri::from_file_path(path!("/repos/app/packages/web")).unwrap(),
        ]
        .into_iter()
        .collect()
    );
}

/// Serves the folders whose `checker.json` names it, like the TypeScript servers that each serve
/// the projects whose TypeScript they check like.
struct CheckerFileFit {
    checker: &'static str,
}

#[async_trait::async_trait]
impl server_activation::ServerProjectFit for CheckerFileFit {
    fn reads(&self, path: &util::rel_path::RelPath) -> bool {
        path.file_name() == Some("checker.json")
    }

    async fn probe(
        &self,
        _: &Path,
        worktree_files: &[PathBuf],
        fs: &dyn Fs,
    ) -> server_activation::ProjectFit {
        let mut serves = false;
        for file in worktree_files {
            serves |= fs.load(file).await.ok().as_deref() == Some(self.checker);
        }
        server_activation::ProjectFit {
            serves,
            installation: None,
        }
    }
}

struct InstalledPackageFit {
    package: &'static str,
    pins_version: bool,
    probes: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl server_activation::ServerProjectFit for InstalledPackageFit {
    async fn probe(
        &self,
        worktree_root: &Path,
        _: &[PathBuf],
        fs: &dyn Fs,
    ) -> server_activation::ProjectFit {
        self.probes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match server_activation::find_installed_package(fs, worktree_root, self.package).await {
            Some(installed) => server_activation::ProjectFit {
                serves: true,
                installation: self.pins_version.then(|| installed.installation()),
            },
            None => server_activation::ProjectFit {
                serves: false,
                installation: None,
            },
        }
    }
}

fn running_server_names(
    project: &Entity<Project>,
    buffer: &Entity<Buffer>,
    cx: &mut TestAppContext,
) -> Vec<String> {
    project.update(cx, |project, cx| {
        project.lsp_store().update(cx, |lsp_store, cx| {
            buffer.update(cx, |buffer, cx| {
                lsp_store
                    .running_language_servers_for_local_buffer(buffer, cx)
                    .map(|(adapter, _)| adapter.name.0.to_string())
                    .collect()
            })
        })
    })
}

#[gpui::test]
async fn test_a_project_fit_picks_one_of_the_alternative_servers(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/projects"),
        json!({
            "app": { "checker.json": "legacy-checker", "main.rs": "fn main() {}" },
        }),
    )
    .await;
    let project = Project::test(fs.clone(), [path!("/projects/app").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    for checker in ["native-checker", "legacy-checker"] {
        language_registry.register_server_project_fit(
            LanguageServerName::new_static(checker),
            Arc::new(CheckerFileFit { checker }),
        );
    }
    let _native_checkers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "native-checker",
            ..FakeLspAdapter::default()
        },
    );
    let _legacy_checkers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "legacy-checker",
            ..FakeLspAdapter::default()
        },
    );

    let (buffer, _handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/projects/app/main.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        running_server_names(&project, &buffer, cx),
        ["legacy-checker"],
        "only the server that fits the project starts"
    );

    fs.save(
        path!("/projects/app/checker.json").as_ref(),
        &"native-checker".into(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        running_server_names(&project, &buffer, cx),
        ["native-checker"],
        "a change to a file the fit reads moves the project to the server that fits it now"
    );
}

#[gpui::test]
async fn test_installing_into_excluded_node_modules_reprobes_the_linter(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/project"),
        json!({
            "package.json": r#"{ "name": "app" }"#,
            ".oxlintrc.json": "{}",
            "main.rs": "fn main() {}",
        }),
    )
    .await;
    let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry.register_server_activation(
        LanguageServerName::new_static("the-linter"),
        language::ServerActivationRule::new(&["**/.oxlintrc.json"], &[]),
    );
    let fit = Arc::new(InstalledPackageFit {
        package: "oxlint",
        pins_version: true,
        probes: std::sync::atomic::AtomicUsize::new(0),
    });
    language_registry
        .register_server_project_fit(LanguageServerName::new_static("the-linter"), fit.clone());
    let mut linters = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-linter",
            ..FakeLspAdapter::default()
        },
    );

    let (buffer, _handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/project/main.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    assert!(running_server_ids(&project, &buffer, cx).is_empty());
    let probes_before = fit.probes.load(std::sync::atomic::Ordering::Relaxed);
    assert!(probes_before > 0);

    fs.insert_tree(
        path!("/project/node_modules/oxlint"),
        json!({ "package.json": r#"{ "name": "oxlint", "version": "1.0.0" }"# }),
    )
    .await;
    cx.run_until_parked();
    let _server = linters.next().await.unwrap();
    cx.run_until_parked();
    assert_eq!(running_server_ids(&project, &buffer, cx).len(), 1);
    let probes_after_install = fit.probes.load(std::sync::atomic::Ordering::Relaxed);
    assert!(probes_after_install > probes_before);

    fs.insert_tree(
        path!("/project/node_modules/oxlint/lib"),
        json!({ "helper.js": "" }),
    )
    .await;
    fs.insert_tree(
        path!("/project/node_modules/.cache"),
        json!({ "chunk.js": "" }),
    )
    .await;
    cx.run_until_parked();
    assert_eq!(
        fit.probes.load(std::sync::atomic::Ordering::Relaxed),
        probes_after_install,
        "files inside installed packages and dot directories do not re-probe"
    );

    fs.remove_file(
        path!("/project/node_modules/oxlint/package.json").as_ref(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();
    assert!(
        running_server_ids(&project, &buffer, cx).is_empty(),
        "removing the package makes the linter inactive"
    );
}

#[gpui::test]
async fn test_open_buffer_via_lsp_case_variant_no_duplicate(cx: &mut TestAppContext) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.executor());
    fs.set_case_sensitive(false);
    fs.insert_tree(
        path!("/root"),
        json!({ "src": { "main.rs": "fn main() {}" } }),
    )
    .await;

    let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let mut fake_servers = language_registry.register_fake_lsp("Rust", FakeLspAdapter::default());

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/root/src/main.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();

    let server_id = project.read_with(cx, |project, cx| {
        project
            .lsp_store()
            .read(cx)
            .language_server_statuses()
            .next()
            .unwrap()
            .0
    });

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/root/SRC/main.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    project.read_with(cx, |project, cx| {
        let worktree = project.worktrees(cx).next().unwrap();
        let entries: Vec<_> = worktree
            .read(cx)
            .snapshot()
            .entries(true, 0)
            .map(|entry| entry.path.as_unix_str().to_string())
            .collect();
        assert_eq!(entries, vec!["", "src", "src/main.rs"]);
    });
}

#[gpui::test]
async fn test_open_buffer_via_lsp_preserves_external_symlink_path(cx: &mut TestAppContext) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/shared"),
        json!({ "pkg": { "def.rs": "pub fn def() {}" } }),
    )
    .await;
    fs.insert_tree(
        path!("/project"),
        json!({ "src": { "main.rs": "fn main() {}" } }),
    )
    .await;
    fs.create_symlink(
        path!("/project/pkg").as_ref(),
        PathBuf::from(path!("/shared/pkg")),
    )
    .await
    .unwrap();

    let (project, server_id) =
        project_with_rust_server(fs, path!("/project"), path!("/project/src/main.rs"), cx).await;

    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/project/pkg/def.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert_eq!(
        buffer_paths(&buffer, cx),
        (
            "pkg/def.rs".to_string(),
            PathBuf::from(path!("/project/pkg/def.rs"))
        )
    );
    assert_eq!(
        worktree_roots(&project, cx),
        vec![PathBuf::from(path!("/project"))]
    );
}

#[gpui::test]
async fn test_open_buffer_via_lsp_maps_external_symlink_target(cx: &mut TestAppContext) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/shared"),
        json!({ "pkg": { "def.rs": "pub fn def() {}", "other.rs": "pub fn other() {}" } }),
    )
    .await;
    fs.insert_tree(
        path!("/project"),
        json!({ "src": { "main.rs": "fn main() {}" } }),
    )
    .await;
    fs.create_symlink(
        path!("/project/pkg").as_ref(),
        PathBuf::from(path!("/shared/pkg")),
    )
    .await
    .unwrap();

    let (project, server_id) =
        project_with_rust_server(fs, path!("/project"), path!("/project/src/main.rs"), cx).await;

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/project/pkg/def.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/shared/pkg/other.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert_eq!(
        buffer_paths(&buffer, cx),
        (
            "pkg/other.rs".to_string(),
            PathBuf::from(path!("/project/pkg/other.rs"))
        )
    );
    assert_eq!(
        worktree_roots(&project, cx),
        vec![PathBuf::from(path!("/project"))]
    );
}

#[gpui::test]
async fn test_open_buffer_via_lsp_maps_external_symlink_target_with_scan_symlinks_always(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    cx.executor().allow_parking();
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.worktree.scan_symlinks = Some(ScanSymlinksSetting::Always);
            });
        });
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/shared"),
        json!({ "pkg": { "other.rs": "pub fn other() {}" } }),
    )
    .await;
    fs.insert_tree(
        path!("/project"),
        json!({ "src": { "main.rs": "fn main() {}" } }),
    )
    .await;
    fs.create_symlink(
        path!("/project/pkg").as_ref(),
        PathBuf::from(path!("/shared/pkg")),
    )
    .await
    .unwrap();

    let (project, server_id) =
        project_with_rust_server(fs, path!("/project"), path!("/project/src/main.rs"), cx).await;

    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/shared/pkg/other.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert_eq!(
        buffer_paths(&buffer, cx),
        (
            "pkg/other.rs".to_string(),
            PathBuf::from(path!("/project/pkg/other.rs"))
        )
    );
    assert_eq!(
        worktree_roots(&project, cx),
        vec![PathBuf::from(path!("/project"))]
    );
}

#[gpui::test]
async fn test_open_buffer_via_lsp_case_variant_in_unscanned_dir(cx: &mut TestAppContext) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.executor());
    fs.set_case_sensitive(false);
    fs.insert_tree(
        path!("/root"),
        json!({
            ".gitignore": "ignored\n",
            "src": { "main.rs": "fn main() {}" },
            "ignored": { "lib.rs": "pub fn lib() {}" },
        }),
    )
    .await;

    let (project, server_id) =
        project_with_rust_server(fs, path!("/root"), path!("/root/src/main.rs"), cx).await;
    assert_eq!(
        worktree_entries(&project, cx),
        vec!["", ".gitignore", "ignored", "src", "src/main.rs"]
    );

    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer_via_lsp(
                Uri::from_file_path(path!("/root/IGNORED/LIB.rs")).unwrap(),
                server_id,
                cx,
            )
        })
        .await
        .unwrap();
    cx.run_until_parked();

    assert_eq!(
        buffer_paths(&buffer, cx),
        (
            "ignored/lib.rs".to_string(),
            PathBuf::from(path!("/root/ignored/lib.rs"))
        )
    );
    assert_eq!(
        worktree_roots(&project, cx),
        vec![PathBuf::from(path!("/root"))]
    );
    assert_eq!(
        worktree_entries(&project, cx),
        vec![
            "",
            ".gitignore",
            "ignored",
            "ignored/lib.rs",
            "src",
            "src/main.rs"
        ]
    );
}

#[test]
fn test_rpc_log_grouping_separates_timed_messages() {
    for (received, direction) in [(false, "Send"), (true, "Receive")] {
        let mut header_state = TestRpcLogHeaderState::new();

        assert_eq!(
            header_state.header_for_message(received, None),
            Some(format!("\n// {direction}:"))
        );
        assert_eq!(header_state.header_for_message(received, None), None);
        assert_eq!(
            header_state.header_for_message(received, Some(Duration::from_millis(53))),
            Some(format!("\n// {direction} (took 53.0ms):"))
        );
        assert_eq!(
            header_state.header_for_message(received, None),
            Some(format!("\n// {direction}:"))
        );
        assert_eq!(header_state.header_for_message(received, None), None);
    }
}

#[test]
fn test_rpc_request_tracker_distinguishes_request_directions() {
    let mut tracker = TestRpcRequestTracker::new();
    let started_at = Instant::now();

    assert_eq!(
        tracker.observe(
            false,
            r#"{"jsonrpc":"2.0","id":1,"method":"textDocument/hover"}"#,
            started_at,
        ),
        None
    );
    assert_eq!(
        tracker.observe(
            true,
            r#"{"jsonrpc":"2.0","id":1,"method":"workspace/configuration"}"#,
            started_at + Duration::from_millis(10),
        ),
        None
    );
    assert_eq!(
        tracker.observe(
            false,
            r#"{"jsonrpc":"2.0","id":1,"result":[]}"#,
            started_at + Duration::from_millis(30),
        ),
        Some(Duration::from_millis(20))
    );
    assert_eq!(
        tracker.observe(
            true,
            r#"{"jsonrpc":"2.0","id":1,"result":null}"#,
            started_at + Duration::from_millis(50),
        ),
        Some(Duration::from_millis(50))
    );
}

#[test]
fn test_rpc_request_tracker_decodes_ids_and_times_cancelled_requests() {
    let mut tracker = TestRpcRequestTracker::new();
    let started_at = Instant::now();

    tracker.observe(
        true,
        r#"{"jsonrpc":"2.0","id":"foo\u002fbar","method":"workspace/configuration"}"#,
        started_at,
    );
    assert_eq!(
        tracker.observe(
            false,
            r#"{"jsonrpc":"2.0","id":"foo/bar","result":[]}"#,
            started_at + Duration::from_millis(25),
        ),
        Some(Duration::from_millis(25))
    );

    tracker.observe(
        false,
        r#"{"jsonrpc":"2.0","id":7,"method":"textDocument/hover"}"#,
        started_at,
    );
    tracker.observe(
        false,
        r#"{"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":7}}"#,
        started_at + Duration::from_millis(1),
    );
    assert_eq!(tracker.pending_request_count(), 1);
    assert_eq!(
        tracker.observe(
            true,
            r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32800,"message":"Request was cancelled"}}"#,
            started_at + Duration::from_millis(10),
        ),
        Some(Duration::from_millis(10))
    );
    assert_eq!(tracker.pending_request_count(), 0);
}

#[test]
fn test_rpc_request_tracker_bounds_unanswered_requests() {
    let mut tracker = TestRpcRequestTracker::new();
    let started_at = Instant::now();
    let max_pending_requests = TestRpcRequestTracker::max_pending_requests();

    for id in 0..=max_pending_requests {
        tracker.observe(
            false,
            &format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/hover"}}"#),
            started_at + Duration::from_nanos(id as u64),
        );
    }

    assert_eq!(tracker.pending_request_count(), max_pending_requests);
    assert_eq!(
        tracker.observe(
            true,
            r#"{"jsonrpc":"2.0","id":0,"result":null}"#,
            started_at + Duration::from_secs(1),
        ),
        None
    );
    assert!(
        tracker
            .observe(
                true,
                r#"{"jsonrpc":"2.0","id":1,"result":null}"#,
                started_at + Duration::from_secs(1),
            )
            .is_some()
    );
}

#[test]
fn test_rpc_log_duration_proto_roundtrip() {
    let log_type = LanguageServerLogType::Rpc {
        received: true,
        elapsed: Some(Duration::from_micros(1234)),
    };

    assert_eq!(
        LanguageServerLogType::from_proto(log_type.to_proto()),
        log_type
    );
}

#[test]
fn test_glob_literal_prefix() {
    assert_eq!(glob_literal_prefix(Path::new("**/*.js")), Path::new(""));
    assert_eq!(
        glob_literal_prefix(Path::new("node_modules/**/*.js")),
        Path::new("node_modules")
    );
    assert_eq!(
        glob_literal_prefix(Path::new("foo/{bar,baz}.js")),
        Path::new("foo")
    );
    assert_eq!(
        glob_literal_prefix(Path::new("foo/bar/baz.js")),
        Path::new("foo/bar/baz.js")
    );

    #[cfg(target_os = "windows")]
    {
        assert_eq!(glob_literal_prefix(Path::new("**\\*.js")), Path::new(""));
        assert_eq!(
            glob_literal_prefix(Path::new("node_modules\\**/*.js")),
            Path::new("node_modules")
        );
        assert_eq!(
            glob_literal_prefix(Path::new("foo/{bar,baz}.js")),
            Path::new("foo")
        );
        assert_eq!(
            glob_literal_prefix(Path::new("foo\\bar\\baz.js")),
            Path::new("foo/bar/baz.js")
        );
    }
}

#[test]
fn test_multi_len_chars_normalization() {
    let mut label = CodeLabel::new(
        "myElˇ (parameter) myElˇ: {\n    foo: string;\n}".to_string(),
        0..6,
        vec![(0..6, HighlightId::new(1))],
    );
    ensure_uniform_list_compatible_label(&mut label);
    assert_eq!(
        label,
        CodeLabel::new(
            "myElˇ (parameter) myElˇ: { foo: string; }".to_string(),
            0..6,
            vec![(0..6, HighlightId::new(1))],
        )
    );
}

#[test]
fn test_completion_label_snippet_normalization() {
    for line_ending in ["\n", "\r\n", "\r"] {
        let text = "
            #[cfg(test)]
            mod tests {
                use super::*;

                #[test]
                fn test_name() {

                }
            }"
        .unindent()
        .replace('\n', line_ending);
        let name_start = text.find("test_name").expect("snippet has a test name");
        let text_len = text.len();
        let mut label = CodeLabel::new(
            text,
            0..text_len,
            vec![
                (0..12, HighlightId::new(1)),
                (name_start..name_start + 9, HighlightId::TABSTOP_REPLACE_ID),
            ],
        );

        ensure_uniform_list_compatible_label(&mut label);

        assert_eq!(
            label,
            CodeLabel::new(
                "#[cfg(test)] mod tests { use super::*; #[test] fn test_name() { } }".to_string(),
                0..67,
                vec![
                    (0..12, HighlightId::new(1)),
                    (50..59, HighlightId::TABSTOP_REPLACE_ID),
                ],
            ),
            "line ending: {line_ending:?}",
        );
    }
}

#[test]
fn test_completion_label_unicode_normalization() {
    for line_ending in ["\n", "\r\n", "\r"] {
        let text = "
            héllo {
                🦀value: 世界,
            }"
        .unindent()
        .replace('\n', line_ending);
        let value_start = text.find("🦀value").expect("label has a value");
        let type_start = text.find("世界").expect("label has a type");
        let text_len = text.len();
        let mut label = CodeLabel::new(
            text,
            value_start..value_start + 9,
            vec![
                (0..text_len, HighlightId::new(0)),
                (0..6, HighlightId::new(1)),
                (
                    value_start..value_start + 9,
                    HighlightId::TABSTOP_REPLACE_ID,
                ),
                (type_start..type_start + 6, HighlightId::new(2)),
            ],
        );

        ensure_uniform_list_compatible_label(&mut label);

        assert_eq!(
            label,
            CodeLabel::new(
                "héllo { 🦀value: 世界, }".to_string(),
                9..18,
                vec![
                    (0..29, HighlightId::new(0)),
                    (0..6, HighlightId::new(1)),
                    (9..18, HighlightId::TABSTOP_REPLACE_ID),
                    (20..26, HighlightId::new(2)),
                ],
            ),
            "line ending: {line_ending:?}",
        );
    }
}

#[test]
fn test_completion_label_whitespace_normalization() {
    for line_ending in ["\n", "\r\n", "\r", "\n\r", "\r\r\n"] {
        for before in ["", " ", " \t "] {
            for after in ["", " ", " \t "] {
                let mut label = CodeLabel::plain(format!("{before}{line_ending}{after}"), None);
                ensure_uniform_list_compatible_label(&mut label);
                assert_eq!(label, CodeLabel::plain(" ".to_string(), None));
            }
        }
    }

    for text in ["", " ", " \t ", "héllo  世界", "héllo\t世界"] {
        let mut label = CodeLabel::plain(text.to_string(), None);
        let expected = label.clone();
        ensure_uniform_list_compatible_label(&mut label);
        assert_eq!(label, expected);
    }
}

#[test]
fn test_trailing_newline_in_completion_documentation() {
    let doc =
        lsp::Documentation::String("Inappropriate argument value (of correct type).\n".to_string());
    let completion_doc: CompletionDocumentation = doc.into();
    assert!(
        matches!(completion_doc, CompletionDocumentation::SingleLine(s) if s == "Inappropriate argument value (of correct type).")
    );

    let doc = lsp::Documentation::String("  some value  \n".to_string());
    let completion_doc: CompletionDocumentation = doc.into();
    assert!(matches!(
        completion_doc,
        CompletionDocumentation::SingleLine(s) if s == "some value"
    ));
}

#[gpui::test]
async fn test_user_initialization_options_override_adapter_arrays(cx: &mut TestAppContext) {
    init_test(cx);

    let user_settings = serde_json::json!({
        "lsp": {
            "the-fake-language-server": {
                "initialization_options": {
                    "preview": {
                        "background": {
                            "enabled": true,
                            "args": ["--data-plane-host=127.0.0.1:23635", "--invert-colors=never"],
                        },
                    },
                    "plugins": ["user-plugin"],
                    "userOnly": ["user"],
                },
            },
        },
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/the-root"),
        json!({
            ".zed": {
                "settings.json": user_settings.to_string(),
            },
            "main.rs": "fn main() {}",
        }),
    )
    .await;

    let project = Project::test(fs, [path!("/the-root").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());

    let sent_initialization_options = Arc::new(Mutex::new(None));
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-fake-language-server",
            initialization_options: Some(json!({
                "preview": {
                    "background": {
                        "args": ["--data-plane-host=127.0.0.1:23635", "--invert-colors=never"],
                        "partialRendering": true,
                    },
                },
                "plugins": ["default-plugin", "user-plugin"],
                "adapterOnly": [1, 2],
            })),
            initializer: Some(Box::new({
                let sent_initialization_options = sent_initialization_options.clone();
                move |fake_server| {
                    let sent_initialization_options = sent_initialization_options.clone();
                    fake_server.set_request_handler::<lsp::request::Initialize, _, _>(
                        move |params, _| {
                            *sent_initialization_options.lock() = params.initialization_options;
                            async move { Ok(lsp::InitializeResult::default()) }
                        },
                    );
                }
            })),
            ..FakeLspAdapter::default()
        },
    );
    cx.run_until_parked();

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/the-root/main.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();

    assert_eq!(
        sent_initialization_options.lock().take(),
        Some(json!({
            "preview": {
                "background": {
                    "enabled": true,
                    "args": ["--data-plane-host=127.0.0.1:23635", "--invert-colors=never"],
                    "partialRendering": true,
                },
            },
            "plugins": ["user-plugin"],
            "adapterOnly": [1, 2],
            "userOnly": ["user"],
        })),
    );
}

#[gpui::test]
async fn test_other_adapters_lsp_configuration_contributions_are_unioned(cx: &mut TestAppContext) {
    init_test(cx);

    let user_settings = serde_json::json!({
        "lsp": {
            "the-fake-language-server": {
                "initialization_options": {
                    "languages": ["user-lang"],
                    "userOnly": true,
                },
            },
        },
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/the-root"),
        json!({
            ".zed": {
                "settings.json": user_settings.to_string(),
            },
            "main.rs": "fn main() {}",
        }),
    )
    .await;

    let project = Project::test(fs, [path!("/the-root").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());

    let main_server_name = LanguageServerName("the-fake-language-server".into());
    for (language, server_name, plugin, lang, memory) in [
        ("Vue", "vue-language-server", "vue-plugin", "vue", 4096),
        (
            "Astro",
            "astro-language-server",
            "astro-plugin",
            "astro",
            2048,
        ),
    ] {
        let contribution = json!({
            "tsserver": {
                "globalPlugins": ["shared-plugin", plugin],
                "maxMemory": memory,
            },
            "languages": [lang],
        });
        language_registry.register_fake_lsp_adapter(
            language,
            FakeLspAdapter {
                name: server_name,
                additional_initialization_options: HashMap::from_iter([(
                    main_server_name.clone(),
                    contribution.clone(),
                )]),
                additional_workspace_configuration: HashMap::from_iter([(
                    main_server_name.clone(),
                    contribution,
                )]),
                ..FakeLspAdapter::default()
            },
        );
    }

    let sent_initialization_options = Arc::new(Mutex::new(None));
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-fake-language-server",
            initialization_options: Some(json!({
                "tsserver": {
                    "globalPlugins": ["default-plugin"],
                },
                "languages": ["default-lang"],
            })),
            initializer: Some(Box::new({
                let sent_initialization_options = sent_initialization_options.clone();
                move |fake_server| {
                    let sent_initialization_options = sent_initialization_options.clone();
                    fake_server.set_request_handler::<lsp::request::Initialize, _, _>(
                        move |params, _| {
                            *sent_initialization_options.lock() = params.initialization_options;
                            async move { Ok(lsp::InitializeResult::default()) }
                        },
                    );
                }
            })),
            ..FakeLspAdapter::default()
        },
    );
    cx.run_until_parked();

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/the-root/main.rs"), cx)
        })
        .await
        .unwrap();
    let mut fake_server = fake_servers.next().await.unwrap();
    let workspace_configuration = fake_server
        .receive_notification::<lsp::notification::DidChangeConfiguration>()
        .await
        .settings;
    cx.run_until_parked();

    assert_eq!(
        sent_initialization_options.lock().take(),
        Some(json!({
            "tsserver": {
                "globalPlugins": ["default-plugin", "shared-plugin", "astro-plugin", "vue-plugin"],
                "maxMemory": 4096,
            },
            "languages": ["user-lang"],
            "userOnly": true,
        })),
    );
    assert_eq!(
        workspace_configuration,
        json!({
            "tsserver": {
                "globalPlugins": ["shared-plugin", "astro-plugin", "vue-plugin"],
                "maxMemory": 4096,
            },
            "languages": ["astro", "vue"],
        }),
    );
}

#[gpui::test]
async fn test_initialization_options_contributions_without_own_options(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/the-root"), json!({ "main.rs": "fn main() {}" }))
        .await;

    let project = Project::test(fs, [path!("/the-root").as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());

    let contribution = json!({
        "tsserver": {
            "globalPlugins": ["vue-plugin"],
        },
    });
    language_registry.register_fake_lsp_adapter(
        "Vue",
        FakeLspAdapter {
            name: "vue-language-server",
            additional_initialization_options: HashMap::from_iter([(
                LanguageServerName("the-fake-language-server".into()),
                contribution.clone(),
            )]),
            ..FakeLspAdapter::default()
        },
    );

    let sent_initialization_options = Arc::new(Mutex::new(None));
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-fake-language-server",
            initialization_options: None,
            initializer: Some(Box::new({
                let sent_initialization_options = sent_initialization_options.clone();
                move |fake_server| {
                    let sent_initialization_options = sent_initialization_options.clone();
                    fake_server.set_request_handler::<lsp::request::Initialize, _, _>(
                        move |params, _| {
                            *sent_initialization_options.lock() =
                                Some(params.initialization_options);
                            async move { Ok(lsp::InitializeResult::default()) }
                        },
                    );
                }
            })),
            ..FakeLspAdapter::default()
        },
    );
    cx.run_until_parked();

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/the-root/main.rs"), cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();

    assert_eq!(
        sent_initialization_options.lock().take(),
        Some(Some(contribution)),
    );
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
async fn project_with_rust_server(
    fs: Arc<FakeFs>,
    root: &str,
    first_file: &str,
    cx: &mut TestAppContext,
) -> (Entity<Project>, LanguageServerId) {
    let project = Project::test(fs, [root.as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let mut fake_servers = language_registry.register_fake_lsp("Rust", FakeLspAdapter::default());

    project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(first_file, cx)
        })
        .await
        .unwrap();
    fake_servers.next().await.unwrap();
    cx.run_until_parked();

    let server_id = project.read_with(cx, |project, cx| {
        project
            .lsp_store()
            .read(cx)
            .language_server_statuses()
            .next()
            .unwrap()
            .0
    });
    (project, server_id)
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn buffer_paths(buffer: &Entity<Buffer>, cx: &TestAppContext) -> (String, PathBuf) {
    buffer.read_with(cx, |buffer, cx| {
        let file = File::from_dyn(buffer.file()).unwrap();
        (file.path.as_unix_str().to_string(), file.abs_path(cx))
    })
}

fn worktree_roots(project: &Entity<Project>, cx: &TestAppContext) -> Vec<PathBuf> {
    project.read_with(cx, |project, cx| {
        project
            .worktrees(cx)
            .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
            .collect()
    })
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn worktree_entries(project: &Entity<Project>, cx: &TestAppContext) -> Vec<String> {
    project.read_with(cx, |project, cx| {
        let worktree = project.worktrees(cx).next().unwrap();
        worktree
            .read(cx)
            .snapshot()
            .entries(true, 0)
            .map(|entry| entry.path.as_unix_str().to_string())
            .collect()
    })
}

struct PauseTest {
    project: Entity<Project>,
    buffer: Entity<Buffer>,
    servers: futures::channel::mpsc::UnboundedReceiver<lsp::FakeLanguageServer>,
    server: lsp::FakeLanguageServer,
    fs: Arc<FakeFs>,
    _handle: OpenLspBufferHandle,
}

impl PauseTest {
    async fn new(cx: &mut TestAppContext) -> Self {
        Self::with_server("the-fake-language-server", cx).await
    }

    async fn with_server(name: &'static str, cx: &mut TestAppContext) -> Self {
        Self::with_adapter(
            FakeLspAdapter {
                name,
                capabilities: lsp::ServerCapabilities {
                    document_formatting_provider: Some(lsp::OneOf::Left(true)),
                    ..lsp::ServerCapabilities::default()
                },
                ..FakeLspAdapter::default()
            },
            cx,
        )
        .await
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    async fn with_adapter(adapter: FakeLspAdapter, cx: &mut TestAppContext) -> Self {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({ "main.rs": "fn main() {}\n", "other.rs": "fn other() {}" }),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        let language_registry = project.read_with(cx, |project, _| project.languages().clone());
        language_registry.add(rust_lang());
        let mut servers = language_registry.register_fake_lsp("Rust", adapter);
        let (buffer, _handle) = project
            .update(cx, |project, cx| {
                project.open_local_buffer_with_lsp(path!("/project/main.rs"), cx)
            })
            .await
            .unwrap();
        let server = servers.next().await.unwrap();
        cx.run_until_parked();
        // The files were created just now, and changes on disk delay the pause.
        cx.executor().advance_clock(Duration::from_secs(31));
        Self {
            project,
            buffer,
            servers,
            server,
            fs,
            _handle,
        }
    }

    fn pause(&self, cx: &mut TestAppContext) -> bool {
        self.pause_scope(PauseScope::AllServers, cx)
    }

    fn pause_scope(&self, scope: PauseScope, cx: &mut TestAppContext) -> bool {
        let paused = self.project.update(cx, |project, cx| {
            project.lsp_store().update(cx, |lsp_store, cx| {
                lsp_store.pause_language_servers(scope, cx)
            })
        });
        cx.run_until_parked();
        paused
    }

    fn resume(&self, cx: &mut TestAppContext) {
        self.project.update(cx, |project, cx| {
            project
                .lsp_store()
                .update(cx, |lsp_store, cx| lsp_store.resume_language_servers(cx))
        });
        cx.run_until_parked();
    }

    fn started_server(&mut self) -> Option<lsp::FakeLanguageServer> {
        self.servers.next().now_or_never().flatten()
    }

    fn running_servers(&self, cx: &mut TestAppContext) -> Vec<LanguageServerId> {
        running_server_ids(&self.project, &self.buffer, cx)
    }

    fn messages(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.buffer.read_with(cx, |buffer, _| {
            buffer
                .snapshot()
                .diagnostics_in_range::<_, usize>(0..buffer.len(), false)
                .map(|entry| entry.diagnostic.message.to_string())
                .collect()
        })
    }

    fn has_stale_diagnostics(&self, cx: &mut TestAppContext) -> bool {
        self.stale_diagnostics(cx).is_some()
    }

    fn stale_diagnostics(&self, cx: &mut TestAppContext) -> Option<StaleDiagnostics> {
        self.project.read_with(cx, |project, cx| {
            project.lsp_store().read(cx).stale_diagnostics()
        })
    }
}

fn error(message: &str) -> lsp::Diagnostic {
    lsp::Diagnostic {
        range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 2)),
        severity: Some(lsp::DiagnosticSeverity::ERROR),
        message: message.to_string().into(),
        ..lsp::Diagnostic::default()
    }
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn publish(server: &lsp::FakeLanguageServer, path: &str, messages: &[&str]) {
    server.notify::<lsp::notification::PublishDiagnostics>(lsp::PublishDiagnosticsParams {
        uri: Uri::from_file_path(path).unwrap(),
        version: None,
        diagnostics: messages.iter().map(|message| error(message)).collect(),
    });
}

#[gpui::test]
async fn test_paused_servers_stop_and_their_diagnostics_stay_until_replaced(
    cx: &mut TestAppContext,
) {
    let mut test = PauseTest::new(cx).await;
    publish(&test.server, path!("/project/main.rs"), &["old problem"]);
    cx.run_until_parked();
    let server_ids = test.running_servers(cx);
    assert_eq!(server_ids.len(), 1);

    assert!(test.pause(cx));
    assert!(test.running_servers(cx).is_empty());
    assert_eq!(test.messages(cx), ["old problem"]);
    assert!(test.has_stale_diagnostics(cx));

    test.resume(cx);
    let server = test
        .started_server()
        .expect("showing the project starts its server again");
    assert_eq!(
        test.running_servers(cx),
        server_ids,
        "the server keeps its ID, so that its diagnostics replace the old ones"
    );
    assert_eq!(
        test.messages(cx),
        ["old problem"],
        "the old problems stay until the server reports the file"
    );

    publish(&server, path!("/project/main.rs"), &["new problem"]);
    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    assert_eq!(test.messages(cx), ["new problem"]);
    assert!(!test.has_stale_diagnostics(cx));
}

#[gpui::test]
async fn test_diagnostics_that_a_resumed_server_does_not_report_are_dropped(
    cx: &mut TestAppContext,
) {
    let mut test = PauseTest::new(cx).await;
    publish(&test.server, path!("/project/main.rs"), &["open file"]);
    publish(&test.server, path!("/project/other.rs"), &["closed file"]);
    cx.run_until_parked();
    let error_count = |test: &PauseTest, cx: &mut TestAppContext| {
        test.project
            .read_with(cx, |project, cx| project.diagnostic_summary(false, cx))
            .error_count
    };
    assert!(test.pause(cx));
    test.resume(cx);
    let server = test.started_server().unwrap();
    publish(&server, path!("/project/main.rs"), &["open file"]);
    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    assert_eq!(error_count(&test, cx), 2);
    assert!(test.has_stale_diagnostics(cx));

    cx.executor().advance_clock(Duration::from_secs(31));
    cx.run_until_parked();
    assert_eq!(error_count(&test, cx), 1);
    assert_eq!(test.messages(cx), ["open file"]);
    assert!(!test.has_stale_diagnostics(cx));
}

#[gpui::test]
async fn test_busy_servers_are_not_paused(cx: &mut TestAppContext) {
    let test = PauseTest::new(cx).await;

    test.buffer
        .update(cx, |buffer, cx| buffer.edit([(0..0, "// ")], None, cx));
    assert!(!test.pause(cx), "a file has unsaved changes");
    test.project
        .update(cx, |project, cx| {
            project.save_buffer(test.buffer.clone(), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    // Saving changes a file on disk, which delays the pause too.
    cx.executor().advance_clock(Duration::from_secs(31));

    test.server.start_progress("indexing").await;
    cx.run_until_parked();
    assert!(!test.pause(cx), "the server indexes the project");
    test.server.end_progress("indexing");
    cx.run_until_parked();

    let (answer, answered) = futures::channel::oneshot::channel::<()>();
    let answered = Arc::new(Mutex::new(Some(answered)));
    test.server
        .set_request_handler::<lsp::request::Formatting, _, _>(move |_, _| {
            let answered = answered.lock().take();
            async move {
                if let Some(answered) = answered {
                    answered.await.ok();
                }
                Ok(None)
            }
        });
    let format = test.project.update(cx, |project, cx| {
        project.format(
            [test.buffer.clone()].into_iter().collect(),
            LspFormatTarget::Buffers,
            false,
            FormatTrigger::Manual,
            cx,
        )
    });
    cx.run_until_parked();
    assert!(!test.pause(cx), "a request is not answered");
    answer.send(()).unwrap();
    format.await.unwrap();
    cx.run_until_parked();

    assert!(test.pause(cx));
}

#[gpui::test]
async fn test_changes_on_disk_and_opened_files_start_no_paused_server(cx: &mut TestAppContext) {
    let mut test = PauseTest::new(cx).await;
    assert!(test.pause(cx));

    test.fs
        .insert_file(path!("/project/main.rs"), b"fn changed() {}".to_vec())
        .await;
    cx.run_until_parked();
    let _other = test
        .project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/project/other.rs"), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    test.buffer
        .read_with(cx, |buffer, _| assert_eq!(buffer.text(), "fn changed() {}"));
    assert!(test.started_server().is_none());

    test.resume(cx);
    let mut server = test.started_server().unwrap();
    let mut opened = Vec::new();
    for _ in 0..2 {
        opened.push(
            server
                .receive_notification::<lsp::notification::DidOpenTextDocument>()
                .await
                .text_document
                .text,
        );
    }
    opened.sort();
    assert_eq!(opened, ["fn changed() {}", "fn other() {}"]);
}

#[gpui::test]
async fn test_formatting_a_file_of_a_paused_project_starts_its_server(cx: &mut TestAppContext) {
    let mut test = PauseTest::new(cx).await;
    assert!(test.pause(cx));

    let format = test.project.update(cx, |project, cx| {
        project.format(
            [test.buffer.clone()].into_iter().collect(),
            LspFormatTarget::Buffers,
            false,
            FormatTrigger::Save,
            cx,
        )
    });
    let server = test.servers.next().await.unwrap();
    server.set_request_handler::<lsp::request::Formatting, _, _>(|_, _| async move {
        Ok(Some(vec![lsp::TextEdit::new(
            lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 0)),
            "// formatted\n".to_string(),
        )]))
    });
    format.await.unwrap();
    test.buffer.read_with(cx, |buffer, _| {
        assert_eq!(buffer.text(), "// formatted\nfn main() {}\n")
    });
}

#[gpui::test]
async fn test_incomplete_diagnostics_of_a_loading_server_do_not_replace_kept_ones(
    cx: &mut TestAppContext,
) {
    let mut test = PauseTest::new(cx).await;
    publish(
        &test.server,
        path!("/project/main.rs"),
        &["found by the compiler"],
    );
    cx.run_until_parked();
    assert!(test.pause(cx));
    test.resume(cx);
    let server = test.started_server().unwrap();

    server.start_progress("indexing").await;
    publish(&server, path!("/project/main.rs"), &[]);
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(
        test.messages(cx),
        ["found by the compiler"],
        "a server that still loads the project has not found everything"
    );
    assert!(test.has_stale_diagnostics(cx));

    test.buffer
        .update(cx, |buffer, cx| buffer.edit([(0..0, "// ")], None, cx));
    publish(&server, path!("/project/main.rs"), &["while typing"]);
    cx.run_until_parked();
    assert_eq!(
        test.messages(cx),
        ["while typing"],
        "text that the user types is checked at once"
    );
    assert!(!test.has_stale_diagnostics(cx));
}

#[gpui::test]
async fn test_a_server_that_is_slow_to_load_is_paused_separately(cx: &mut TestAppContext) {
    let mut test = PauseTest::with_server("rust-analyzer", cx).await;
    let server_ids = test.running_servers(cx);

    assert!(test.pause_scope(PauseScope::FastServers, cx));
    assert_eq!(test.running_servers(cx), server_ids);
    test.resume(cx);
    assert!(
        test.started_server().is_none(),
        "the server kept running, so nothing has to start"
    );
    assert_eq!(test.running_servers(cx), server_ids);

    assert!(test.pause_scope(PauseScope::FastServers, cx));
    assert!(test.pause_scope(PauseScope::AllServers, cx));
    assert!(test.running_servers(cx).is_empty());
}

#[gpui::test]
async fn test_kept_diagnostics_are_marked_when_the_server_fails_or_takes_too_long(
    cx: &mut TestAppContext,
) {
    let mut test = PauseTest::new(cx).await;
    publish(&test.server, path!("/project/main.rs"), &["kept"]);
    cx.run_until_parked();
    assert!(test.pause(cx));
    test.resume(cx);
    let server = test.started_server().unwrap();

    server.start_progress("indexing").await;
    cx.run_until_parked();
    assert_eq!(test.stale_diagnostics(cx), Some(StaleDiagnostics::Checking));
    for _ in 0..11 {
        cx.executor().advance_clock(Duration::from_secs(60));
        cx.run_until_parked();
    }
    assert_eq!(
        test.stale_diagnostics(cx),
        Some(StaleDiagnostics::Unanswered)
    );
    assert_eq!(test.messages(cx), ["kept"]);

    server.end_progress("indexing");
    publish(&server, path!("/project/main.rs"), &["confirmed"]);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(test.messages(cx), ["confirmed"]);
    assert_eq!(test.stale_diagnostics(cx), None);

    assert!(test.pause(cx));
    test.resume(cx);
    let server = test.started_server().unwrap();
    // The language registry holds the fake server too, so dropping it here would not end it.
    cx.executor()
        .spawn(server.server.shutdown().unwrap())
        .detach();
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(35));
    cx.run_until_parked();
    assert_eq!(
        test.stale_diagnostics(cx),
        Some(StaleDiagnostics::Unanswered),
        "the server exited"
    );
    assert_eq!(test.messages(cx), ["confirmed"]);
}

#[gpui::test]
async fn test_servers_are_paused_in_a_pause_between_file_changes(cx: &mut TestAppContext) {
    let test = PauseTest::new(cx).await;
    let change_file = async |cx: &mut TestAppContext| {
        test.fs
            .insert_file(path!("/project/other.rs"), b"fn changed() {}".to_vec())
            .await;
        cx.run_until_parked();
    };

    change_file(cx).await;
    assert!(!test.pause(cx), "an agent may be at work");
    cx.executor().advance_clock(Duration::from_secs(31));
    assert!(test.pause(cx));
    test.resume(cx);

    for _ in 0..15 {
        change_file(cx).await;
        assert!(!test.pause(cx));
        cx.executor().advance_clock(Duration::from_secs(20));
    }
    change_file(cx).await;
    assert!(
        test.pause(cx),
        "changes without a pause don't keep the servers for longer than five minutes"
    );
}

#[gpui::test]
async fn test_answers_of_rust_analyzer_while_it_loads_do_not_replace_kept_diagnostics(
    cx: &mut TestAppContext,
) {
    let answer = Arc::new(Mutex::new(vec!["kept"]));
    let mut test = PauseTest::with_adapter(
        FakeLspAdapter {
            name: "rust-analyzer",
            capabilities: lsp::ServerCapabilities {
                diagnostic_provider: Some(lsp::DiagnosticServerCapabilities::Options(
                    lsp::DiagnosticOptions::default(),
                )),
                ..lsp::ServerCapabilities::default()
            },
            initializer: Some(Box::new({
                let answer = answer.clone();
                move |server| {
                    let answer = answer.clone();
                    server.set_request_handler::<lsp::request::DocumentDiagnosticRequest, _, _>(
                        move |_, _| {
                            let items =
                                answer.lock().iter().map(|message| error(message)).collect();
                            async move {
                                Ok(lsp::DocumentDiagnosticReportResult::Report(
                                    lsp::DocumentDiagnosticReport::Full(
                                        lsp::RelatedFullDocumentDiagnosticReport {
                                            related_documents: None,
                                            full_document_diagnostic_report:
                                                lsp::FullDocumentDiagnosticReport {
                                                    result_id: None,
                                                    items,
                                                },
                                        },
                                    ),
                                ))
                            }
                        },
                    );
                }
            })),
            ..FakeLspAdapter::default()
        },
        cx,
    )
    .await;
    let pull = async |test: &PauseTest, cx: &mut TestAppContext| {
        test.project
            .update(cx, |project, cx| {
                project.lsp_store().update(cx, |lsp_store, cx| {
                    lsp_store.pull_diagnostics_for_buffer(test.buffer.clone(), cx)
                })
            })
            .await
            .unwrap();
    };
    pull(&test, cx).await;
    assert_eq!(test.messages(cx), ["kept"]);
    assert!(test.pause(cx));

    answer.lock().clear();
    test.resume(cx);
    let server = test.started_server().unwrap();
    server.start_progress("indexing").await;
    pull(&test, cx).await;
    cx.executor().advance_clock(Duration::from_secs(20));
    cx.run_until_parked();
    assert_eq!(
        test.messages(cx),
        ["kept"],
        "rust-analyzer finds nothing before it has loaded the project"
    );

    *answer.lock() = vec!["found again"];
    server.end_progress("indexing");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(
        test.messages(cx),
        ["found again"],
        "the server is asked again once it has loaded the project"
    );
    assert_eq!(test.stale_diagnostics(cx), None);
}

/// Offers to rename `main` to `start` in `fn main() {}`.
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn rename_edit(document_version: Option<i32>) -> lsp::WorkspaceEdit {
    let uri = Uri::from_file_path(path!("/project/main.rs")).unwrap();
    let edit = lsp::TextEdit::new(
        lsp::Range::new(lsp::Position::new(0, 3), lsp::Position::new(0, 7)),
        "start".to_string(),
    );
    if document_version.is_some() {
        lsp::WorkspaceEdit {
            document_changes: Some(lsp::DocumentChanges::Edits(vec![lsp::TextDocumentEdit {
                text_document: lsp::OptionalVersionedTextDocumentIdentifier {
                    uri,
                    version: document_version,
                },
                edits: vec![lsp::Edit::Plain(edit)],
            }])),
            ..lsp::WorkspaceEdit::default()
        }
    } else {
        lsp::WorkspaceEdit {
            changes: Some([(uri, vec![edit])].into_iter().collect()),
            ..lsp::WorkspaceEdit::default()
        }
    }
}

fn code_action_adapter() -> FakeLspAdapter {
    FakeLspAdapter {
        capabilities: lsp::ServerCapabilities {
            code_action_provider: Some(lsp::CodeActionProviderCapability::Options(
                lsp::CodeActionOptions {
                    resolve_provider: Some(true),
                    ..lsp::CodeActionOptions::default()
                },
            )),
            completion_provider: Some(lsp::CompletionOptions::default()),
            document_formatting_provider: Some(lsp::OneOf::Left(true)),
            ..lsp::ServerCapabilities::default()
        },
        ..FakeLspAdapter::default()
    }
}

/// Requests a code action, restarts the server, optionally with a line added at the top of the
/// file meanwhile, and returns the outcome of applying the action together with the text.
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
async fn apply_action_of_a_stopped_server(
    edit: Option<lsp::WorkspaceEdit>,
    changes_file: bool,
    cx: &mut TestAppContext,
) -> (Result<(), String>, String) {
    let mut test = PauseTest::with_adapter(code_action_adapter(), cx).await;
    test.server
        .set_request_handler::<lsp::request::CodeActionRequest, _, _>(move |_, _| {
            let edit = edit.clone();
            async move {
                Ok(Some(vec![lsp::CodeActionOrCommand::CodeAction(
                    lsp::CodeAction {
                        title: "Rename to start".into(),
                        data: edit.is_none().then(|| json!({ "id": 1 })),
                        edit,
                        ..lsp::CodeAction::default()
                    },
                )]))
            }
        });
    let action = test
        .project
        .update(cx, |project, cx| {
            project.code_actions(&test.buffer, 0..0, None, cx)
        })
        .await
        .unwrap()
        .unwrap()
        .remove(0);

    assert!(test.pause(cx));
    if changes_file {
        test.fs
            .insert_file(
                path!("/project/main.rs"),
                b"// a comment\nfn main() {}\n".to_vec(),
            )
            .await;
        cx.run_until_parked();
    }
    test.resume(cx);
    let server = test.started_server().unwrap();
    server.set_request_handler::<lsp::request::CodeActionResolveRequest, _, _>(
        |mut action, _| async move {
            if action.edit.is_none() {
                action.edit = Some(rename_edit(None));
            }
            Ok(action)
        },
    );

    let result = test
        .project
        .update(cx, |project, cx| {
            project.apply_code_action(test.buffer.clone(), action, true, cx)
        })
        .await
        .map(|_| ())
        .map_err(|error| format!("{error:#}"));
    let text = test.buffer.read_with(cx, |buffer, _| buffer.text());
    (result, text)
}

#[gpui::test]
async fn test_edits_of_a_stopped_server_follow_the_text_of_their_version(cx: &mut TestAppContext) {
    let (result, text) =
        apply_action_of_a_stopped_server(Some(rename_edit(Some(0))), true, cx).await;
    assert_eq!(
        text, "// a comment\nfn start() {}\n",
        "the edit is for the text before the restart, not for the first text of the new server"
    );
    assert_eq!(result, Ok(()));
}

#[gpui::test]
async fn test_edits_of_a_stopped_server_without_a_version_are_refused_after_a_change(
    cx: &mut TestAppContext,
) {
    let (result, text) = apply_action_of_a_stopped_server(Some(rename_edit(None)), true, cx).await;
    assert_eq!(text, "// a comment\nfn main() {}\n");
    assert!(result.unwrap_err().contains("changed in the meantime"));
}

#[gpui::test]
async fn test_actions_of_a_stopped_server_are_not_completed_after_a_change(
    cx: &mut TestAppContext,
) {
    let (result, text) = apply_action_of_a_stopped_server(None, true, cx).await;
    assert_eq!(text, "// a comment\nfn main() {}\n");
    assert!(result.unwrap_err().contains("changed in the meantime"));
}

#[gpui::test]
async fn test_actions_of_a_stopped_server_work_while_the_file_is_unchanged(
    cx: &mut TestAppContext,
) {
    let (result, text) = apply_action_of_a_stopped_server(Some(rename_edit(None)), false, cx).await;
    assert_eq!((result, text.as_str()), (Ok(()), "fn start() {}\n"));
}

#[gpui::test]
async fn test_completion_and_formatting_work_after_the_servers_were_paused(
    cx: &mut TestAppContext,
) {
    let mut test = PauseTest::with_adapter(code_action_adapter(), cx).await;
    assert!(test.pause(cx));
    test.resume(cx);
    let server = test.started_server().unwrap();
    server.set_request_handler::<lsp::request::Completion, _, _>(|_, _| async move {
        Ok(Some(lsp::CompletionResponse::Array(vec![
            lsp::CompletionItem {
                label: "new_server".into(),
                ..lsp::CompletionItem::default()
            },
        ])))
    });
    server.set_request_handler::<lsp::request::Formatting, _, _>(|_, _| async move {
        Ok(Some(vec![lsp::TextEdit::new(
            lsp::Range::new(lsp::Position::new(1, 0), lsp::Position::new(1, 0)),
            "// formatted\n".to_string(),
        )]))
    });

    // Typed after the return: the server has to know the text to format it in the right place.
    test.buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "// typed\n")], None, cx)
    });
    let completions = test
        .project
        .update(cx, |project, cx| {
            project.completions(
                &test.buffer,
                0,
                lsp::CompletionContext {
                    trigger_kind: lsp::CompletionTriggerKind::INVOKED,
                    trigger_character: None,
                },
                cx,
            )
        })
        .await
        .unwrap();
    let labels = completions
        .iter()
        .flat_map(|response| &response.completions)
        .map(|completion| completion.label.text.clone())
        .collect::<Vec<_>>();
    assert_eq!(labels, ["new_server"]);

    test.project
        .update(cx, |project, cx| {
            project.format(
                [test.buffer.clone()].into_iter().collect(),
                LspFormatTarget::Buffers,
                false,
                FormatTrigger::Save,
                cx,
            )
        })
        .await
        .unwrap();
    test.buffer.read_with(cx, |buffer, _| {
        assert_eq!(buffer.text(), "// typed\n// formatted\nfn main() {}\n")
    });
}
