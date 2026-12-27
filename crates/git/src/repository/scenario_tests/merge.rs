use super::*;

#[gpui::test]
async fn a_merge_conflict_in_a_linked_worktree_is_reported_only_there_and_aborts_cleanly(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let (main, linked) = conflicting_linked_worktree(&sandbox);
    let main_head = head(&main);
    let feature_head = head(&linked);
    let main_repository = open(&main, cx);
    let repository = open(&linked, cx);

    let outcome = repository
        .merge("main".to_string(), environment())
        .await
        .unwrap();

    assert!(matches!(outcome, MergeOutcome::Conflicted { .. }));
    assert_eq!(
        repository.operation_in_progress().await.unwrap(),
        Some(RepositoryOperation::Merge)
    );
    assert_eq!(main_repository.operation_in_progress().await.unwrap(), None);
    assert!(repository.merge_message().await.unwrap().contains("main"));
    assert_eq!(main_repository.merge_message().await, None);

    repository.merge_abort(environment()).await.unwrap();

    assert_eq!(repository.operation_in_progress().await.unwrap(), None);
    assert_eq!(head(&linked), feature_head);
    assert_eq!(read(&linked, "file.txt"), "feature\n");
    assert_eq!(head(&main), main_head);
    assert_eq!(porcelain(&main), "");
}

#[gpui::test]
async fn a_merge_refused_because_of_staged_files_names_each_of_them(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "with space.txt", "base\n", "second file");
    git(&main, &["checkout", "-b", "feature"]);
    commit_file(&main, "file.txt", "feature\n", "feature change");
    commit_file(&main, "with space.txt", "feature\n", "feature change");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "main.txt", "main\n", "main change");
    write(&main, "file.txt", "staged\n");
    write(&main, "with space.txt", "staged\n");
    git(&main, &["add", "--all"]);
    let before = head(&main);

    let error = open(&main, cx)
        .merge("feature".to_string(), environment())
        .await
        .expect_err("the staged files are in the way");

    let failure = error
        .downcast_ref::<GitFailure>()
        .expect("the failure is classified");
    assert_eq!(
        failure.kind,
        GitFailureKind::LocalChangesWouldBeOverwritten {
            files: vec!["file.txt".to_string(), "with space.txt".to_string()]
        }
    );
    assert_eq!(head(&main), before);
    assert_eq!(read(&main, "with space.txt"), "staged\n");
}
