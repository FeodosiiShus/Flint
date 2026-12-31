//! What a launch of the app shows.

use super::*;
#[cfg(unix)]
use std::{os::unix::net::UnixDatagram, time::Duration};

/// Some platforms show a window as soon as it exists, so its first frame already has to be
/// what stays there.
#[gpui::test]
async fn test_a_launch_without_a_project_shows_the_empty_file_at_once(cx: &mut TestAppContext) {
    let app_state = init_test(cx);

    let launch =
        cx.spawn(async move |mut cx| crate::restore_or_create_workspace(app_state, &mut cx).await);
    while cx.windows().is_empty() {
        assert!(cx.executor().tick(), "a window should open");
    }

    let window = cx.windows()[0]
        .downcast::<MultiWorkspace>()
        .expect("an editor window");
    let has_item = window
        .read_with(cx, |multi_workspace, cx| {
            multi_workspace
                .workspace()
                .read(cx)
                .active_item(cx)
                .is_some()
        })
        .expect("the window is open");
    assert!(has_item, "instead of the start page");
    launch.await.expect("the window opens");
}

#[gpui::test]
async fn test_e2e_new_window_setting_restores_workspace_when_no_paths(cx: &mut TestAppContext) {
    let app_state = init_test(cx);

    app_state
        .fs
        .as_fake()
        .insert_tree(path!("/project"), json!({ "file.txt": "content" }))
        .await;

    cx.update(|cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.cli_default_open_behavior =
                    Some(settings::CliDefaultOpenBehavior::NewWindow);
            });
        });
    });

    let session_id = cx.read(|cx| app_state.session.read(cx).id().to_owned());

    open_workspace_file(path!("/project"), Default::default(), app_state.clone(), cx).await;
    assert_eq!(cx.windows().len(), 1);

    let multi_workspace = cx.windows()[0].downcast::<MultiWorkspace>().unwrap();
    let serialization_tasks = multi_workspace
        .update(cx, |multi_workspace, window, cx| {
            multi_workspace.flush_all_serialization(window, cx)
        })
        .unwrap();
    futures::future::join_all(serialization_tasks).await;

    multi_workspace
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);

    cx.update(|cx| {
        app_state.session.update(cx, |app_session, _cx| {
            app_session.replace_session_for_test(Session::test_with_old_session(session_id));
        });
    });

    let (status, prompt_shown) = run_cli_with_zed_handler(
        cx,
        app_state,
        make_cli_open_request(Vec::new(), cli::OpenBehavior::Default),
        None,
    );

    assert_eq!(status, 0);
    assert!(
        !prompt_shown,
        "no prompt should be shown when no windows exist"
    );
    assert_eq!(cx.windows().len(), 1);

    let restored_window = cx.windows()[0].downcast::<MultiWorkspace>().unwrap();
    restored_window
        .read_with(cx, |multi_workspace, cx| {
            let root_paths = multi_workspace.workspace().read(cx).root_paths(cx);
            assert!(
                root_paths
                    .iter()
                    .any(|path| path.as_ref() == Path::new(path!("/project"))),
                "expected CLI launch with no paths to restore /project, got {root_paths:?}"
            );
        })
        .unwrap();
}

/// A `cli` call with `--user-data-dir` opens its project in the Flint that
/// already uses that folder: the running Flint listens on the socket of its
/// data folder and handles the call like any other open request. A socket
/// file left behind by a crashed Flint is taken over, not left to keep the
/// next start from listening.
#[cfg(unix)]
#[gpui::test]
async fn test_a_cli_call_with_a_data_folder_reaches_the_flint_that_uses_it(
    cx: &mut TestAppContext,
) {
    // The listening thread and the `cli` thread run outside the scheduler.
    cx.executor().allow_parking();
    let app_state = init_test(cx);
    let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
    // The project the second call names, in the file system the test app uses.
    let project = data_dir.path().join("project-b");
    app_state
        .fs
        .as_fake()
        .insert_tree(project.to_str().expect("a path is text"), json!(null))
        .await;

    // The remains of a Flint that crashed on this folder.
    let socket = data_dir.path().join(format!(
        "zed-{}.sock",
        *release_channel::RELEASE_CHANNEL_NAME
    ));
    drop(UnixDatagram::bind(&socket).expect("a socket can be bound"));

    let (first_window_tx, first_window_rx) = oneshot::channel();
    let restore_finished = cx
        .spawn({
            let app_state = app_state.clone();
            async move |mut cx| {
                crate::restore_or_create_workspace(app_state, &mut cx)
                    .await
                    .expect("the first window opens");
                first_window_tx.send(()).ok();
            }
        })
        .shared();
    restore_finished.clone().await;
    assert_eq!(cx.windows().len(), 1, "the running Flint has its window");

    let (open_listener, open_rx) = OpenListener::new();
    listen_for_cli_connections_in(open_listener.clone(), data_dir.path())
        .expect("the running Flint listens for cli calls");
    cx.update(|cx| OpenListener::set_global(cx, open_listener));
    let serve_task = cx.spawn({
        let restore_finished = restore_finished.clone();
        async move |mut cx| {
            crate::serve_open_requests(
                open_rx,
                restore_finished,
                first_window_rx.shared(),
                app_state,
                &mut cx,
            )
            .await
        }
    });

    // What a second `cli --user-data-dir <folder> <project>` call sends. It
    // comes from a named socket, so the running Flint can answer it: only
    // the answer proves the call was received, not the `send` alone.
    let (server, server_name) =
        ipc::IpcOneShotServer::<IpcHandshake>::new().expect("a cli server can be made");
    let sender =
        UnixDatagram::bind(data_dir.path().join("caller.sock")).expect("a socket can be made");
    sender
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("the answer has a deadline");
    sender
        .connect(&socket)
        .expect("the running Flint answers on its socket");
    sender
        .send(format!("zed-cli://{server_name}").as_bytes())
        .expect("the call reaches the running Flint");
    let mut ack = [0u8; 2];
    let ack_len = sender.recv(&mut ack).expect("the running Flint answers");
    assert_eq!(
        &ack[..ack_len],
        b"ok",
        "the running Flint confirms that it received the call"
    );

    let project_path = project.to_str().expect("a path is text").to_string();
    let cli_thread = std::thread::spawn(move || {
        let (_, handshake) = server.accept().expect("the running Flint connects back");
        handshake
            .requests
            .send(make_cli_open_request(
                vec![project_path],
                cli::OpenBehavior::Default,
            ))
            .expect("an open request can be sent");
        loop {
            match handshake.responses.recv().expect("a response can be read") {
                CliResponse::Exit { status } => return status,
                CliResponse::PromptOpenBehavior => handshake
                    .requests
                    .send(CliRequest::SetOpenBehavior {
                        behavior: cli::CliBehaviorSetting::ExistingWindow,
                    })
                    .expect("an answer can be sent"),
                CliResponse::Ping | CliResponse::Stdout { .. } | CliResponse::Stderr { .. } => {}
            }
        }
    });
    while !cli_thread.is_finished() {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(cli_thread.join().unwrap(), 0, "the call was answered");
    cx.run_until_parked();
    let opened_project = cx.windows().iter().any(|window| {
        let Some(window) = window.downcast::<MultiWorkspace>() else {
            return false;
        };
        window
            .read_with(cx, |multi_workspace, cx| {
                multi_workspace
                    .workspace()
                    .read(cx)
                    .root_paths(cx)
                    .iter()
                    .any(|root| root.ends_with("project-b"))
            })
            .unwrap_or(false)
    });
    assert!(
        opened_project,
        "the running Flint opened the project the second call named"
    );

    // End the serve loop: its task holds the launch's app state.
    drop(serve_task);
    cx.run_until_parked();
    cx.update(|cx| cx.clear_globals());
}
