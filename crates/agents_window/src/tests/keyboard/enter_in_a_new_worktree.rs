use super::*;

#[gpui::test]
async fn enter_while_the_worktree_is_still_checked_starts_the_session(cx: &mut TestAppContext) {
    let Setup {
        app_state,
        code_window,
        launcher: _launcher,
    } = setup_with_files(json!({".git": {}, "a.rs": "a\n"}), cx).await;
    app_state.fs.as_fake().insert_branches(
        Path::new("/code/app/.git"),
        &["main", "review", "origin/main"],
    );
    press(code_window, "cmd-i", cx);
    let agents = agents_window(cx);
    let window: AnyWindowHandle = agents.into();
    install_kiro(agents, cx);
    let form = show_worktree_form(agents, cx);
    agents
        .update(cx, |this, window, cx| {
            let prompt = this.prompt_editor.focus_handle(cx);
            window.focus(&prompt, cx);
        })
        .expect("the agents window is open");
    cx.run_until_parked();

    cx.update_window(window, |_, window, cx| {
        form.update(cx, |form, cx| {
            form.set_mode(
                git_ui_core::worktree_dialog::BranchMode::Existing,
                window,
                cx,
            )
        });
        assert!(!form.read(cx).is_settled(), "the location is being checked");
        let enter = gpui::Keystroke::parse("enter").expect("a key");
        window.dispatch_keystroke(enter, cx);
    })
    .expect("the agents window is open");
    cx.run_until_parked();

    read(agents, cx, |this, _| {
        assert_eq!(this.error, None);
        let session = this.active_session().expect("a session started");
        assert_eq!(session.branch.as_deref(), Some("review"));
    });
}
