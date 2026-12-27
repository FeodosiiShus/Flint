use super::{assert_eq, *};

/// A second launch gets the database of the first one. Both then store the same window, and
/// the text written in the first one since gives way to the older one of the second.
#[gpui::test]
async fn test_a_launch_beside_a_busy_flint_loses_no_text(
    cx: &mut TestAppContext,
    second_cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(path!("/root"), json!({ "a.txt": "a" }))
        .await;
    let data_dir = tempfile::tempdir().expect("a temporary directory can be made");
    let port_zero = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0));
    let _first_claim =
        mac_only_instance::claim_instance(port_zero, data_dir.path()).expect("nothing runs yet");
    let window = open_in_new_window(path!("/root"), &app_state, cx).await;
    write_untitled_file(window, "first words", cx);
    cx.executor().advance_clock(SERIALIZATION_THROTTLE_TIME * 2);
    cx.run_until_parked();

    // The second launch, while the first one is too busy to answer.
    let busy = std::net::TcpListener::bind(port_zero).expect("a port is free");
    let address = busy.local_addr().expect("the listener has an address");
    let mut second_state = second_cx.update(AppState::test);
    Arc::get_mut(&mut second_state)
        .expect("the state is not shared yet")
        .fs = app_state.fs.clone();
    let second_state = init_test_with_state(second_cx, second_state);
    let database = cx.update(|cx| db::AppDatabase::global(cx).clone());
    let first_session = cx.read(|cx| app_state.session.read(cx).id().to_string());
    second_cx.update(|cx| {
        cx.set_global(db::AppDatabase(database));
        second_state.session.update(cx, |session, _| {
            session
                .replace_session_for_test(session::Session::test_with_old_session(first_session));
        });
    });
    let second_claim = mac_only_instance::claim_instance(address, data_dir.path());
    if second_claim.is_some() {
        restore_last_session(&second_state, second_cx).await;
    }

    window
        .update(cx, |multi_workspace, window, cx| {
            let editor = multi_workspace
                .workspace()
                .read(cx)
                .active_item(cx)
                .and_then(|item| item.downcast::<Editor>())
                .expect("the untitled file is open");
            editor.update(cx, |editor, cx| editor.insert(" and more", window, cx));
        })
        .expect("the first window is open");
    cx.executor().advance_clock(SERIALIZATION_THROTTLE_TIME * 2);
    cx.run_until_parked();

    if second_claim.is_some() {
        quit_and_start_again(&second_state, second_cx).await;
    }
    start_again(&app_state, cx);
    restore_last_session(&app_state, cx).await;

    assert_eq!(unsaved_texts(cx), ["first words and more"]);
}
