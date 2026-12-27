use super::*;

#[gpui::test]
async fn cloning_a_url_with_a_trailing_slash_opens_the_cloned_folder(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "one\n", "one");
    let remote = publish(&root);
    let destination = directory.path().join("destination");
    std::fs::create_dir_all(&destination).expect("the destination is created");
    let url = format!("{}/", remote.to_str().expect("the path is valid"));
    let mut harness = Harness::open(cx, directory).await;

    harness.run(git::Clone);
    harness.cx.simulate_input(&url);
    harness.cx.dispatch_action(menu::Confirm);
    harness.cx.run_until_parked();
    let chosen = destination.clone();
    harness
        .cx
        .simulate_path_prompt_response(move |_| Some(vec![chosen]));
    harness.answer_prompt("Add repo to project").await;

    let cloned = destination.join("remote");
    harness
        .wait_for("the cloned worktree", |harness| {
            harness.project.read_with(&harness.cx, |project, cx| {
                project
                    .visible_worktrees(cx)
                    .any(|worktree| worktree.read(cx).abs_path().as_ref() == cloned)
            })
        })
        .await;
    assert_eq!(read(&cloned, "a.txt"), "one\n");
}
