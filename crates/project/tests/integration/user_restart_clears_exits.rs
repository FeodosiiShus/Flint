use collections::HashSet;
use fs::FakeFs;
use futures::StreamExt;
use language::{FakeLspAdapter, rust_lang};
use project::Project;
use serde_json::json;
use util::path;

use crate::init_test;

#[gpui::test]
async fn test_user_restart_clears_unexpected_exit_count(cx: &mut gpui::TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "a.rs": "" })).await;

    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;

    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            name: "the-language-server",
            ..FakeLspAdapter::default()
        },
    );

    let (buffer, _handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/dir/a.rs"), cx)
        })
        .await
        .unwrap();
    let _fake_server = fake_servers.next().await.unwrap();
    cx.executor().run_until_parked();

    // Seed the store's own exit record for this server, as real unexpected
    // exits would have left it, plus the stopped mark a spent budget leaves.
    let lsp_store = project.read_with(cx, |project, _| project.lsp_store());
    let server_name = lsp::LanguageServerName::from("the-language-server");
    lsp_store.update(cx, |lsp_store, cx| {
        let local = lsp_store.as_local_mut().expect("a local project");
        local.stop_language_server_for_test(server_name.clone());
        local.seed_unexpected_exit_for_test(server_name.clone(), cx.background_executor().now());
        assert_eq!(
            local.unexpected_exit_count(&server_name),
            1,
            "the seeded exit must be recorded on the store"
        );
    });

    // A user restart (the one the panel/button drives) must clear both records.
    project.update(cx, |project, cx| {
        project.restart_language_servers_for_buffers(
            vec![buffer.clone()],
            HashSet::default(),
            true,
            cx,
        );
    });
    cx.executor().run_until_parked();

    let _restarted = fake_servers.next().await.unwrap();
    cx.executor().run_until_parked();

    lsp_store.read_with(cx, |lsp_store, _| {
        let local = lsp_store.as_local().expect("a local project");
        assert!(
            !local.is_language_server_stopped(&server_name),
            "a user restart must un-suppress the stopped server"
        );
        assert_eq!(
            local.unexpected_exit_count(&server_name),
            0,
            "a user restart must clear the unexpected-exit count"
        );
    });
}
