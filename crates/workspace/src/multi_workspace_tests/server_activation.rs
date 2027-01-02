use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
};

use fs::{FakeFs, Fs};
use futures::{FutureExt as _, StreamExt as _, channel::mpsc::UnboundedReceiver};
use gpui::{Entity, TestAppContext};
use language::{Buffer, FakeLspAdapter, LanguageRegistry, LanguageServerName, rust_lang};
use lsp::FakeLanguageServer;
use project::Project;
use serde_json::json;
use server_activation::{
    ProjectFit, ServerActivationRule, ServerProjectFit, find_installed_package,
};
use util::path;

use super::{init_test, setup_multi_workspace};
use crate::MultiWorkspace;

struct OxlintFit;

impl ServerProjectFit for OxlintFit {
    fn probe<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        worktree_root: &'life1 Path,
        _: &'life2 [PathBuf],
        fs: &'life3 dyn Fs,
    ) -> std::pin::Pin<Box<dyn Future<Output = ProjectFit> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            match find_installed_package(fs, worktree_root, "oxlint").await {
                Some(installed) => ProjectFit {
                    serves: true,
                    installation: Some(installed.installation()),
                },
                None => ProjectFit {
                    serves: false,
                    installation: None,
                },
            }
        })
    }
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

async fn insert_worktree_projects(fs: &FakeFs) {
    fs.insert_tree(
        path!("/repos/app"),
        json!({
            ".git": {
                "worktrees": {
                    "feature": {
                        "commondir": "../..",
                        "HEAD": "ref: refs/heads/feature",
                        "gitdir": "/worktrees/feature/.git",
                    },
                },
            },
            "node_modules": {
                "oxlint": { "package.json": r#"{ "name": "oxlint", "version": "1.20.0" }"# },
            },
            "package.json": r#"{ "name": "app" }"#,
        }),
    )
    .await;
    fs.insert_tree(
        path!("/worktrees/feature"),
        json!({
            ".git": "gitdir: /repos/app/.git/worktrees/feature",
            ".linterrc": "",
            "package.json": r#"{ "name": "feature" }"#,
            "src": { "main.rs": "fn main() {}" },
        }),
    )
    .await;
}

fn register_repository_linter(
    language_registry: &LanguageRegistry,
) -> UnboundedReceiver<FakeLanguageServer> {
    language_registry.add(rust_lang());
    language_registry.register_server_activation(
        LanguageServerName::new_static("the-linter"),
        ServerActivationRule::new(&["**/.linterrc"], &[]),
    );
    language_registry.register_server_project_fit(
        LanguageServerName::new_static("the-linter"),
        Arc::new(OxlintFit),
    );
    language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-linter",
            capabilities: workspace_folder_capabilities(),
            ..FakeLspAdapter::default()
        },
    )
}

fn assert_multi_workspace_has_project_tabs(
    multi_workspace: &Entity<MultiWorkspace>,
    project_main: &Entity<Project>,
    project_worktree: &Entity<Project>,
    cx: &mut TestAppContext,
) {
    multi_workspace.read_with(cx, |multi_workspace, cx| {
        assert_eq!(multi_workspace.workspaces().count(), 2);
        assert!(multi_workspace.workspaces().any(|workspace| {
            workspace.read(cx).project().entity_id() == project_worktree.entity_id()
        }));
        assert!(multi_workspace.workspaces().any(|workspace| {
            workspace.read(cx).project().entity_id() == project_main.entity_id()
        }));
    });
}

fn assert_worktree_has_running_linter(
    project_main: &Entity<Project>,
    project_worktree: &Entity<Project>,
    buffer: &Entity<Buffer>,
    cx: &mut TestAppContext,
) {
    let worktree_servers = project_worktree.update(cx, |project, cx| {
        project.lsp_store().update(cx, |lsp_store, cx| {
            buffer.update(cx, |buffer, cx| {
                lsp_store
                    .running_language_servers_for_local_buffer(buffer, cx)
                    .map(|(_, server)| server.server_id())
                    .collect::<Vec<_>>()
            })
        })
    });
    assert_eq!(
        worktree_servers.len(),
        1,
        "the worktree project tab keeps its running linter server"
    );
    assert_eq!(
        project_main.read_with(cx, |project, cx| {
            project
                .lsp_store()
                .read(cx)
                .language_server_statuses()
                .count()
        }),
        0,
        "the main repository project tab has no language servers of its own"
    );
}

#[gpui::test]
async fn test_worktree_project_tab_gets_language_servers_from_its_repository(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    insert_worktree_projects(&fs).await;
    cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));

    let project_main = Project::test(fs.clone(), [path!("/repos/app").as_ref()], cx).await;
    let project_worktree = Project::test(fs, [path!("/worktrees/feature").as_ref()], cx).await;
    let language_registry =
        project_worktree.read_with(cx, |project, _| project.languages().clone());
    let mut linters = register_repository_linter(&language_registry);

    let (buffer, _handle) = project_worktree
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/worktrees/feature/src/main.rs"), cx)
        })
        .await
        .unwrap();
    linters.next().await.unwrap();
    cx.run_until_parked();
    assert!(
        linters.next().now_or_never().is_none(),
        "the worktree project starts the linter installed in its repository"
    );

    let main_lsp_store_id =
        project_main.read_with(cx, |project, _| project.lsp_store().entity_id());
    let worktree_lsp_store_id =
        project_worktree.read_with(cx, |project, _| project.lsp_store().entity_id());
    assert_ne!(
        main_lsp_store_id, worktree_lsp_store_id,
        "each project tab keeps its own LSP store"
    );

    let (multi_workspace, cx) =
        setup_multi_workspace(&[project_main.clone(), project_worktree.clone()], cx);
    assert_multi_workspace_has_project_tabs(&multi_workspace, &project_main, &project_worktree, cx);
    assert_worktree_has_running_linter(&project_main, &project_worktree, &buffer, cx);
}
