#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 4244 lines")
)]
mod conflict_set_tests {
    use std::{path::Path, sync::mpsc};

    use crate::Project;

    use fs::{FakeFs, Fs};
    use git::{
        repository::{RepoPath, repo_path},
        status::{FileStatus, StatusCode, TrackedStatus, UnmergedStatus, UnmergedStatusCode},
    };
    use gpui::{BackgroundExecutor, TestAppContext};
    use project::git_store::*;
    use serde_json::json;
    use text::{Buffer, BufferId, OffsetRangeExt, Point, ReplicaId, ToOffset as _};
    use unindent::Unindent as _;
    use util::{path, rel_path::rel_path};

    #[test]
    fn test_parse_conflicts_in_buffer() {
        // Create a buffer with conflict markers
        let test_content = r#"
            This is some text before the conflict.
            <<<<<<< HEAD
            This is our version
            =======
            This is their version
            >>>>>>> branch-name

            Another conflict:
            <<<<<<< HEAD
            Our second change
            ||||||| merged common ancestors
            Original content
            =======
            Their second change
            >>>>>>> branch-name
        "#
        .unindent();

        let buffer_id = BufferId::new(1).unwrap();
        let buffer = Buffer::new(ReplicaId::LOCAL, buffer_id, test_content);
        let snapshot = buffer.snapshot();

        let conflict_snapshot = ConflictSet::parse(&snapshot);
        assert_eq!(conflict_snapshot.conflicts.len(), 2);

        let first = &conflict_snapshot.conflicts[0];
        assert!(first.base.is_none());
        assert_eq!(first.ours_branch_name.as_ref(), "HEAD");
        assert_eq!(first.theirs_branch_name.as_ref(), "branch-name");
        let our_text = snapshot
            .text_for_range(first.ours.clone())
            .collect::<String>();
        let their_text = snapshot
            .text_for_range(first.theirs.clone())
            .collect::<String>();
        assert_eq!(our_text, "This is our version\n");
        assert_eq!(their_text, "This is their version\n");

        let second = &conflict_snapshot.conflicts[1];
        assert!(second.base.is_some());
        assert_eq!(second.ours_branch_name.as_ref(), "HEAD");
        assert_eq!(second.theirs_branch_name.as_ref(), "branch-name");
        let our_text = snapshot
            .text_for_range(second.ours.clone())
            .collect::<String>();
        let their_text = snapshot
            .text_for_range(second.theirs.clone())
            .collect::<String>();
        let base_text = snapshot
            .text_for_range(second.base.as_ref().unwrap().clone())
            .collect::<String>();
        assert_eq!(our_text, "Our second change\n");
        assert_eq!(their_text, "Their second change\n");
        assert_eq!(base_text, "Original content\n");

        // Test conflicts_in_range
        let range = snapshot.anchor_before(0)..snapshot.anchor_before(snapshot.len());
        let conflicts_in_range = conflict_snapshot.conflicts_in_range(range, &snapshot);
        assert_eq!(conflicts_in_range.len(), 2);

        // Test with a range that includes only the first conflict
        let first_conflict_end = conflict_snapshot.conflicts[0].range.end;
        let range = snapshot.anchor_before(0)..first_conflict_end;
        let conflicts_in_range = conflict_snapshot.conflicts_in_range(range, &snapshot);
        assert_eq!(conflicts_in_range.len(), 1);

        // Test with a range that includes only the second conflict
        let second_conflict_start = conflict_snapshot.conflicts[1].range.start;
        let range = second_conflict_start..snapshot.anchor_before(snapshot.len());
        let conflicts_in_range = conflict_snapshot.conflicts_in_range(range, &snapshot);
        assert_eq!(conflicts_in_range.len(), 1);

        // Test with a range that doesn't include any conflicts
        let range = buffer.anchor_after(first_conflict_end.to_next_offset(&buffer))
            ..buffer.anchor_before(second_conflict_start.to_previous_offset(&buffer));
        let conflicts_in_range = conflict_snapshot.conflicts_in_range(range, &snapshot);
        assert_eq!(conflicts_in_range.len(), 0);
    }

    #[test]
    fn test_parse_conflicts_with_empty_sides() {
        let test_content = r#"
            <<<<<<< HEAD
            =======
            their version
            >>>>>>> branch
            <<<<<<< HEAD
            our version
            =======
            >>>>>>> branch
        "#
        .unindent();

        let mut buffer = Buffer::new(ReplicaId::LOCAL, BufferId::new(1).unwrap(), test_content);
        let conflict_snapshot = ConflictSet::parse(&buffer.snapshot());
        assert_eq!(conflict_snapshot.conflicts.len(), 2);

        for conflict in conflict_snapshot.conflicts.iter() {
            for side in [&conflict.ours, &conflict.theirs] {
                assert!(side.start.cmp(&side.end, &buffer).is_le(), "{side:?}");
            }
        }
        assert_eq!(
            conflict_snapshot.conflicts[0].ours.to_point(&buffer),
            Point::new(1, 0)..Point::new(1, 0)
        );
        assert_eq!(
            conflict_snapshot.conflicts[1].theirs.to_point(&buffer),
            Point::new(7, 0)..Point::new(7, 0)
        );

        // Text typed into an empty side becomes part of that side.
        let ours = conflict_snapshot.conflicts[0].ours.clone();
        buffer.edit([(Point::new(1, 0)..Point::new(1, 0), "resolution\n")]);
        assert_eq!(ours.to_point(&buffer), Point::new(1, 0)..Point::new(2, 0));
    }

    #[test]
    fn test_nested_conflict_markers() {
        // Create a buffer with nested conflict markers
        let test_content = r#"
            This is some text before the conflict.
            <<<<<<< HEAD
            This is our version
            <<<<<<< HEAD
            This is a nested conflict marker
            =======
            This is their version in a nested conflict
            >>>>>>> branch-nested
            =======
            This is their version
            >>>>>>> branch-name
        "#
        .unindent();

        let buffer_id = BufferId::new(1).unwrap();
        let buffer = Buffer::new(ReplicaId::LOCAL, buffer_id, test_content);
        let snapshot = buffer.snapshot();

        let conflict_snapshot = ConflictSet::parse(&snapshot);

        assert_eq!(conflict_snapshot.conflicts.len(), 1);

        // The conflict should have our version, their version, but no base
        let conflict = &conflict_snapshot.conflicts[0];
        assert!(conflict.base.is_none());
        assert_eq!(conflict.ours_branch_name.as_ref(), "HEAD");
        assert_eq!(conflict.theirs_branch_name.as_ref(), "branch-nested");

        // Check that the nested conflict was detected correctly
        let our_text = snapshot
            .text_for_range(conflict.ours.clone())
            .collect::<String>();
        assert_eq!(our_text, "This is a nested conflict marker\n");
        let their_text = snapshot
            .text_for_range(conflict.theirs.clone())
            .collect::<String>();
        assert_eq!(their_text, "This is their version in a nested conflict\n");
    }

    #[test]
    fn test_conflict_markers_at_eof() {
        let test_content = r#"
            <<<<<<< ours
            =======
            This is their version
            >>>>>>> "#
            .unindent();
        let buffer_id = BufferId::new(1).unwrap();
        let buffer = Buffer::new(ReplicaId::LOCAL, buffer_id, test_content);
        let snapshot = buffer.snapshot();

        let conflict_snapshot = ConflictSet::parse(&snapshot);
        assert_eq!(conflict_snapshot.conflicts.len(), 1);
        assert_eq!(
            conflict_snapshot.conflicts[0].ours_branch_name.as_ref(),
            "ours"
        );
        assert_eq!(
            conflict_snapshot.conflicts[0].theirs_branch_name.as_ref(),
            "Origin" // default branch name if there is none
        );
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn conflict_sides(text: &str) -> Vec<(String, String)> {
        let buffer = Buffer::new(
            ReplicaId::LOCAL,
            BufferId::new(1).unwrap(),
            text.to_string(),
        );
        let snapshot = buffer.snapshot();
        ConflictSet::parse(&snapshot)
            .conflicts
            .iter()
            .map(|conflict| {
                (
                    snapshot.text_for_range(conflict.ours.clone()).collect(),
                    snapshot.text_for_range(conflict.theirs.clone()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn test_heading_underline_is_not_a_conflict_separator() {
        let text = "\
<<<<<<< HEAD
Our title
===========
=======
Their title
============
>>>>>>> branch
";

        assert_eq!(
            conflict_sides(text),
            [(
                "Our title\n===========\n".to_string(),
                "Their title\n============\n".to_string()
            )]
        );
    }

    #[test]
    fn test_unfinished_conflict_does_not_leak_into_the_next_one() {
        let text = "\
<<<<<<< HEAD
one
=======
two
<<<<<<< HEAD
three
=======
four
>>>>>>> branch
";

        assert_eq!(
            conflict_sides(text),
            [("three\n".to_string(), "four\n".to_string())]
        );
    }

    #[test]
    fn test_conflicts_in_range() {
        // Create a buffer with conflict markers
        let test_content = r#"
            one
            <<<<<<< HEAD1
            two
            =======
            three
            >>>>>>> branch1
            four
            five
            <<<<<<< HEAD2
            six
            =======
            seven
            >>>>>>> branch2
            eight
            nine
            <<<<<<< HEAD3
            ten
            =======
            eleven
            >>>>>>> branch3
            twelve
            <<<<<<< HEAD4
            thirteen
            =======
            fourteen
            >>>>>>> branch4
            fifteen
        "#
        .unindent();

        let buffer_id = BufferId::new(1).unwrap();
        let buffer = Buffer::new(ReplicaId::LOCAL, buffer_id, test_content.clone());
        let snapshot = buffer.snapshot();

        let conflict_snapshot = ConflictSet::parse(&snapshot);
        assert_eq!(conflict_snapshot.conflicts.len(), 4);
        assert_eq!(
            conflict_snapshot.conflicts[0].ours_branch_name.as_ref(),
            "HEAD1"
        );
        assert_eq!(
            conflict_snapshot.conflicts[0].theirs_branch_name.as_ref(),
            "branch1"
        );
        assert_eq!(
            conflict_snapshot.conflicts[1].ours_branch_name.as_ref(),
            "HEAD2"
        );
        assert_eq!(
            conflict_snapshot.conflicts[1].theirs_branch_name.as_ref(),
            "branch2"
        );
        assert_eq!(
            conflict_snapshot.conflicts[2].ours_branch_name.as_ref(),
            "HEAD3"
        );
        assert_eq!(
            conflict_snapshot.conflicts[2].theirs_branch_name.as_ref(),
            "branch3"
        );
        assert_eq!(
            conflict_snapshot.conflicts[3].ours_branch_name.as_ref(),
            "HEAD4"
        );
        assert_eq!(
            conflict_snapshot.conflicts[3].theirs_branch_name.as_ref(),
            "branch4"
        );

        let range = test_content.find("seven").unwrap()..test_content.find("eleven").unwrap();
        let range = buffer.anchor_before(range.start)..buffer.anchor_after(range.end);
        assert_eq!(
            conflict_snapshot.conflicts_in_range(range, &snapshot),
            &conflict_snapshot.conflicts[1..=2]
        );

        let range = test_content.find("one").unwrap()..test_content.find("<<<<<<< HEAD2").unwrap();
        let range = buffer.anchor_before(range.start)..buffer.anchor_after(range.end);
        assert_eq!(
            conflict_snapshot.conflicts_in_range(range, &snapshot),
            &conflict_snapshot.conflicts[0..=1]
        );

        let range =
            test_content.find("eight").unwrap() - 1..test_content.find(">>>>>>> branch3").unwrap();
        let range = buffer.anchor_before(range.start)..buffer.anchor_after(range.end);
        assert_eq!(
            conflict_snapshot.conflicts_in_range(range, &snapshot),
            &conflict_snapshot.conflicts[1..=2]
        );

        let range = test_content.find("thirteen").unwrap() - 1..test_content.len();
        let range = buffer.anchor_before(range.start)..buffer.anchor_after(range.end);
        assert_eq!(
            conflict_snapshot.conflicts_in_range(range, &snapshot),
            &conflict_snapshot.conflicts[3..=3]
        );
    }

    #[gpui::test]
    async fn test_conflict_updates(executor: BackgroundExecutor, cx: &mut TestAppContext) {
        zlog::init_test();
        cx.update(|cx| {
            settings::init(cx);
        });
        let initial_text = "
            one
            two
            three
            four
            five
        "
        .unindent();
        let fs = FakeFs::new(executor);
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": initial_text,
            }),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        let (git_store, buffer) = project.update(cx, |project, cx| {
            (
                project.git_store().clone(),
                project.open_local_buffer(path!("/project/a.txt"), cx),
            )
        });
        let buffer = buffer.await.unwrap();
        let conflict_set = git_store
            .update(cx, |git_store, cx| {
                git_store.open_conflict_set(buffer.clone(), cx)
            })
            .await;
        let (events_tx, events_rx) = mpsc::channel::<ConflictSetUpdate>();
        let _conflict_set_subscription = cx.update(|cx| {
            cx.subscribe(&conflict_set, move |_, event, _| {
                events_tx.send(event.clone()).ok();
            })
        });
        let conflicts_snapshot =
            conflict_set.read_with(cx, |conflict_set, _| conflict_set.snapshot());
        assert!(conflicts_snapshot.conflicts.is_empty());

        buffer.update(cx, |buffer, cx| {
            buffer.edit(
                [
                    (4..4, "<<<<<<< HEAD\n"),
                    (14..14, "=======\nTWO\n>>>>>>> branch\n"),
                ],
                None,
                cx,
            );
        });

        cx.run_until_parked();
        events_rx.try_recv().expect_err(
            "no conflicts should be registered as long as the file's status is unchanged",
        );

        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.unmerged_paths.insert(
                repo_path("a.txt"),
                UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Updated,
                },
            );
            // Cause the repository to update cached conflicts
            state.refs.insert("MERGE_HEAD".into(), "123".into())
        })
        .unwrap();

        cx.run_until_parked();
        let update = events_rx
            .try_recv()
            .expect("status change should trigger conflict parsing");
        assert_eq!(update.old_range, 0..0);
        assert_eq!(update.new_range, 0..1);

        let conflict = conflict_set.read_with(cx, |conflict_set, _| {
            conflict_set.snapshot().conflicts[0].clone()
        });
        cx.update(|cx| {
            conflict.resolve(buffer.clone(), std::slice::from_ref(&conflict.theirs), cx);
        });

        cx.run_until_parked();
        let update = events_rx
            .try_recv()
            .expect("conflicts should be removed after resolution");
        assert_eq!(update.old_range, 0..1);
        assert_eq!(update.new_range, 0..0);
    }

    #[gpui::test]
    async fn test_conflict_updates_without_merge_head(
        executor: BackgroundExecutor,
        cx: &mut TestAppContext,
    ) {
        zlog::init_test();
        cx.update(|cx| {
            settings::init(cx);
        });

        let initial_text = "
            zero
            <<<<<<< HEAD
            one
            =======
            two
            >>>>>>> Stashed Changes
            three
        "
        .unindent();

        let fs = FakeFs::new(executor);
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": initial_text,
            }),
        )
        .await;

        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        let (git_store, buffer) = project.update(cx, |project, cx| {
            (
                project.git_store().clone(),
                project.open_local_buffer(path!("/project/a.txt"), cx),
            )
        });

        cx.run_until_parked();
        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.unmerged_paths.insert(
                RepoPath::from_rel_path(rel_path("a.txt")),
                UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Updated,
                },
            )
        })
        .unwrap();

        let buffer = buffer.await.unwrap();

        // Open the conflict set for a file that currently has conflicts.
        let conflict_set = git_store
            .update(cx, |git_store, cx| {
                git_store.open_conflict_set(buffer.clone(), cx)
            })
            .await;

        cx.run_until_parked();
        conflict_set.update(cx, |conflict_set, cx| {
            let conflict_range = conflict_set.snapshot().conflicts[0]
                .range
                .to_point(buffer.read(cx));
            assert_eq!(conflict_range, Point::new(1, 0)..Point::new(6, 0));
        });

        // Simulate the conflict being removed by e.g. staging the file.
        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.unmerged_paths.remove(&repo_path("a.txt"))
        })
        .unwrap();

        cx.run_until_parked();
        conflict_set.update(cx, |conflict_set, _| {
            assert!(!conflict_set.has_conflict);
            assert_eq!(conflict_set.snapshot.conflicts.len(), 0);
        });

        // Simulate the conflict being re-added.
        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.unmerged_paths.insert(
                repo_path("a.txt"),
                UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Updated,
                },
            )
        })
        .unwrap();

        cx.run_until_parked();
        conflict_set.update(cx, |conflict_set, cx| {
            let conflict_range = conflict_set.snapshot().conflicts[0]
                .range
                .to_point(buffer.read(cx));
            assert_eq!(conflict_range, Point::new(1, 0)..Point::new(6, 0));
        });
    }

    #[gpui::test]
    async fn test_conflict_updates_with_delayed_merge_head_conflicts(
        executor: BackgroundExecutor,
        cx: &mut TestAppContext,
    ) {
        zlog::init_test();
        cx.update(|cx| {
            settings::init(cx);
        });

        let initial_text = "
            one
            two
            three
            four
        "
        .unindent();

        let conflicted_text = "
            one
            <<<<<<< HEAD
            two
            =======
            TWO
            >>>>>>> branch
            three
            four
        "
        .unindent();

        let resolved_text = "
            one
            TWO
            three
            four
        "
        .unindent();

        let fs = FakeFs::new(executor);
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": initial_text,
            }),
        )
        .await;

        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        let (git_store, buffer) = project.update(cx, |project, cx| {
            (
                project.git_store().clone(),
                project.open_local_buffer(path!("/project/a.txt"), cx),
            )
        });
        let buffer = buffer.await.unwrap();
        let conflict_set = git_store
            .update(cx, |git_store, cx| {
                git_store.open_conflict_set(buffer.clone(), cx)
            })
            .await;

        let (events_tx, events_rx) = mpsc::channel::<ConflictSetUpdate>();
        let _conflict_set_subscription = cx.update(|cx| {
            cx.subscribe(&conflict_set, move |_, event, _| {
                events_tx.send(event.clone()).ok();
            })
        });

        cx.run_until_parked();
        events_rx
            .try_recv()
            .expect_err("conflict set should start empty");

        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.refs.insert("MERGE_HEAD".into(), "123".into())
        })
        .unwrap();

        cx.run_until_parked();
        events_rx
            .try_recv()
            .expect_err("merge head without conflicted paths should not publish conflicts");
        conflict_set.update(cx, |conflict_set, _| {
            assert!(!conflict_set.has_conflict);
            assert_eq!(conflict_set.snapshot.conflicts.len(), 0);
        });

        buffer.update(cx, |buffer, cx| {
            buffer.set_text(conflicted_text.clone(), cx);
        });
        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.unmerged_paths.insert(
                repo_path("a.txt"),
                UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Updated,
                },
            );
        })
        .unwrap();

        cx.run_until_parked();
        let update = events_rx
            .try_recv()
            .expect("conflicts should appear once conflicted paths are visible");
        assert_eq!(update.old_range, 0..0);
        assert_eq!(update.new_range, 0..1);
        conflict_set.update(cx, |conflict_set, cx| {
            assert!(conflict_set.has_conflict);
            let conflict_range = conflict_set.snapshot().conflicts[0]
                .range
                .to_point(buffer.read(cx));
            assert_eq!(conflict_range, Point::new(1, 0)..Point::new(6, 0));
        });

        buffer.update(cx, |buffer, cx| {
            buffer.set_text(resolved_text.clone(), cx);
        });

        cx.run_until_parked();
        let update = events_rx
            .try_recv()
            .expect("resolved buffer text should clear visible conflict markers");
        assert_eq!(update.old_range, 0..1);
        assert_eq!(update.new_range, 0..0);
        conflict_set.update(cx, |conflict_set, _| {
            assert!(conflict_set.has_conflict);
            assert_eq!(conflict_set.snapshot.conflicts.len(), 0);
        });

        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.refs.insert("MERGE_HEAD".into(), "456".into());
        })
        .unwrap();

        cx.run_until_parked();
        events_rx.try_recv().expect_err(
            "merge-head change without unmerged-path changes should not emit marker updates",
        );
        conflict_set.update(cx, |conflict_set, _| {
            assert!(conflict_set.has_conflict);
            assert_eq!(conflict_set.snapshot.conflicts.len(), 0);
        });

        fs.with_git_state(path!("/project/.git").as_ref(), true, |state| {
            state.unmerged_paths.remove(&repo_path("a.txt"));
            state.refs.remove("MERGE_HEAD");
        })
        .unwrap();

        cx.run_until_parked();
        let update = events_rx.try_recv().expect(
            "status catch-up should emit a no-op update when clearing stale conflict state",
        );
        assert_eq!(update.old_range, 0..0);
        assert_eq!(update.new_range, 0..0);
        assert!(update.buffer_range.is_none());
        conflict_set.update(cx, |conflict_set, _| {
            assert!(!conflict_set.has_conflict);
            assert_eq!(conflict_set.snapshot.conflicts.len(), 0);
        });
    }

    #[gpui::test]
    async fn test_load_conflict_stages_stage_and_unresolve(
        executor: BackgroundExecutor,
        cx: &mut TestAppContext,
    ) {
        zlog::init_test();
        cx.update(|cx| {
            settings::init(cx);
        });
        let fs = FakeFs::new(executor);
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": "stale\n",
                "b.txt": "stale\n",
            }),
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_conflict_for_repo(
            dot_git,
            "a.txt",
            Some("one\ntwo\n"),
            Some("one\nours\n"),
            Some("one\ntheirs\n"),
        );
        fs.set_conflict_for_repo(
            dot_git,
            "b.txt",
            Some("base\n"),
            Some("modified by us\n"),
            None,
        );
        fs.set_merge_message_for_repo(dot_git, Some("Merge branch 'feature'"));

        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        cx.run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let both_modified = repo_path("a.txt");
        let deleted_by_them = repo_path("b.txt");
        let expected_both_modified_status = FileStatus::Unmerged(UnmergedStatus {
            first_head: UnmergedStatusCode::Updated,
            second_head: UnmergedStatusCode::Updated,
        });

        repository.read_with(cx, |repository, _| {
            assert_eq!(
                repository
                    .status_for_path(&both_modified)
                    .map(|entry| entry.status),
                Some(expected_both_modified_status)
            );
            assert_eq!(
                repository
                    .status_for_path(&deleted_by_them)
                    .map(|entry| entry.status),
                Some(FileStatus::Unmerged(UnmergedStatus {
                    first_head: UnmergedStatusCode::Updated,
                    second_head: UnmergedStatusCode::Deleted,
                }))
            );
            assert!(repository.has_conflict(&both_modified));
            assert_eq!(
                repository.merge.message.as_deref(),
                Some("Merge branch 'feature'")
            );
        });

        let expected_both_modified_stages = ConflictStages {
            base: Some("one\ntwo\n".to_string()),
            ours: Some("one\nours\n".to_string()),
            theirs: Some("one\ntheirs\n".to_string()),
        };
        let stages = repository
            .update(cx, |repository, cx| {
                repository.load_conflict_stages(both_modified.clone(), cx)
            })
            .await
            .unwrap();
        assert_eq!(stages, expected_both_modified_stages);
        let stages = repository
            .update(cx, |repository, cx| {
                repository.load_conflict_stages(deleted_by_them.clone(), cx)
            })
            .await
            .unwrap();
        assert_eq!(
            stages,
            ConflictStages {
                base: Some("base\n".to_string()),
                ours: Some("modified by us\n".to_string()),
                theirs: None,
            }
        );

        fs.write(Path::new(path!("/project/a.txt")), b"one\nresolved\n")
            .await
            .unwrap();
        repository
            .update(cx, |repository, cx| {
                repository.stage_entries(vec![both_modified.clone()], cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
        repository.read_with(cx, |repository, _| {
            assert_eq!(
                repository
                    .status_for_path(&both_modified)
                    .map(|entry| entry.status),
                Some(FileStatus::Tracked(TrackedStatus {
                    index_status: StatusCode::Modified,
                    worktree_status: StatusCode::Unmodified,
                }))
            );
            assert!(
                repository.had_conflict_on_last_merge_head_change(&both_modified),
                "a staged conflict stays listed as resolved while the merge is in progress"
            );
            assert!(
                repository
                    .status_for_path(&deleted_by_them)
                    .is_some_and(|entry| entry.status.is_conflicted()),
                "staging one path must not resolve another"
            );
        });

        repository
            .update(cx, |repository, cx| {
                repository.unresolve_paths(vec![both_modified.clone()], cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
        repository.read_with(cx, |repository, _| {
            assert_eq!(
                repository
                    .status_for_path(&both_modified)
                    .map(|entry| entry.status),
                Some(expected_both_modified_status)
            );
        });
        assert_eq!(
            fs.load(Path::new(path!("/project/a.txt"))).await.unwrap(),
            "<<<<<<< HEAD\none\nours\n=======\none\ntheirs\n>>>>>>> MERGE_HEAD\n"
        );
        let stages = repository
            .update(cx, |repository, cx| {
                repository.load_conflict_stages(both_modified.clone(), cx)
            })
            .await
            .unwrap();
        assert_eq!(stages, expected_both_modified_stages);
    }
}

mod git_traversal {
    use std::{path::Path, time::Duration};

    use collections::HashMap;
    use project::{
        Project,
        git_store::{RepositoryId, RepositorySnapshot},
    };

    use fs::FakeFs;
    use git::status::{
        FileStatus, GitSummary, StatusCode, TrackedSummary, UnmergedStatus, UnmergedStatusCode,
    };
    use gpui::TestAppContext;
    use project::GitTraversal;

    use serde_json::json;
    use settings::SettingsStore;
    use util::{
        path,
        rel_path::{RelPath, rel_path},
    };

    const CONFLICT: FileStatus = FileStatus::Unmerged(UnmergedStatus {
        first_head: UnmergedStatusCode::Updated,
        second_head: UnmergedStatusCode::Updated,
    });
    const ADDED: GitSummary = GitSummary {
        index: TrackedSummary::ADDED,
        count: 1,
        ..GitSummary::UNCHANGED
    };
    const MODIFIED: GitSummary = GitSummary {
        index: TrackedSummary::MODIFIED,
        count: 1,
        ..GitSummary::UNCHANGED
    };

    #[gpui::test]
    async fn test_git_traversal_with_one_repo(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                "x": {
                    ".git": {},
                    "x1.txt": "foo",
                    "x2.txt": "bar",
                    "y": {
                        ".git": {},
                        "y1.txt": "baz",
                        "y2.txt": "qux"
                    },
                    "z.txt": "sneaky..."
                },
                "z": {
                    ".git": {},
                    "z1.txt": "quux",
                    "z2.txt": "quuux"
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/x/.git")),
            &[
                ("x2.txt", StatusCode::Modified.index()),
                ("z.txt", StatusCode::Added.index()),
            ],
        );
        fs.set_status_for_repo(Path::new(path!("/root/x/y/.git")), &[("y1.txt", CONFLICT)]);
        fs.set_status_for_repo(
            Path::new(path!("/root/z/.git")),
            &[("z2.txt", StatusCode::Added.index())],
        );

        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let (repo_snapshots, worktree_snapshot) = project.read_with(cx, |project, cx| {
            (
                project.git_store().read(cx).repo_snapshots(cx),
                project.worktrees(cx).next().unwrap().read(cx).snapshot(),
            )
        });

        let traversal = GitTraversal::new(
            &repo_snapshots,
            worktree_snapshot.traverse_from_path(
                true,
                false,
                true,
                RelPath::from_unix_str("x").unwrap(),
            ),
        );
        let entries = traversal
            .map(|entry| (entry.path.clone(), entry.git_summary))
            .collect::<Vec<_>>();
        pretty_assertions::assert_eq!(
            entries,
            [
                (rel_path("x/x1.txt").into(), GitSummary::UNCHANGED),
                (rel_path("x/x2.txt").into(), MODIFIED),
                (rel_path("x/y/y1.txt").into(), GitSummary::CONFLICT),
                (rel_path("x/y/y2.txt").into(), GitSummary::UNCHANGED),
                (rel_path("x/z.txt").into(), ADDED),
                (rel_path("z/z1.txt").into(), GitSummary::UNCHANGED),
                (rel_path("z/z2.txt").into(), ADDED),
            ]
        )
    }

    #[gpui::test]
    async fn test_git_traversal_with_nested_repos(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                "x": {
                    ".git": {},
                    "x1.txt": "foo",
                    "x2.txt": "bar",
                    "y": {
                        ".git": {},
                        "y1.txt": "baz",
                        "y2.txt": "qux"
                    },
                    "z.txt": "sneaky..."
                },
                "z": {
                    ".git": {},
                    "z1.txt": "quux",
                    "z2.txt": "quuux"
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/x/.git")),
            &[
                ("x2.txt", StatusCode::Modified.index()),
                ("z.txt", StatusCode::Added.index()),
            ],
        );
        fs.set_status_for_repo(Path::new(path!("/root/x/y/.git")), &[("y1.txt", CONFLICT)]);

        fs.set_status_for_repo(
            Path::new(path!("/root/z/.git")),
            &[("z2.txt", StatusCode::Added.index())],
        );

        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let (repo_snapshots, worktree_snapshot) = project.read_with(cx, |project, cx| {
            (
                project.git_store().read(cx).repo_snapshots(cx),
                project.worktrees(cx).next().unwrap().read(cx).snapshot(),
            )
        });

        // Sanity check the propagation for x/y and z
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("x/y", GitSummary::CONFLICT),
                ("x/y/y1.txt", GitSummary::CONFLICT),
                ("x/y/y2.txt", GitSummary::UNCHANGED),
            ],
        );
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("z", ADDED),
                ("z/z1.txt", GitSummary::UNCHANGED),
                ("z/z2.txt", ADDED),
            ],
        );

        // Test one of the fundamental cases of propagation blocking, the transition from one git repository to another
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("x", MODIFIED + ADDED),
                ("x/y", GitSummary::CONFLICT),
                ("x/y/y1.txt", GitSummary::CONFLICT),
            ],
        );

        // Sanity check everything around it
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("x", MODIFIED + ADDED),
                ("x/x1.txt", GitSummary::UNCHANGED),
                ("x/x2.txt", MODIFIED),
                ("x/y", GitSummary::CONFLICT),
                ("x/y/y1.txt", GitSummary::CONFLICT),
                ("x/y/y2.txt", GitSummary::UNCHANGED),
                ("x/z.txt", ADDED),
            ],
        );

        // Test the other fundamental case, transitioning from git repository to non-git repository
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("", GitSummary::UNCHANGED),
                ("x", MODIFIED + ADDED),
                ("x/x1.txt", GitSummary::UNCHANGED),
            ],
        );

        // And all together now
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("", GitSummary::UNCHANGED),
                ("x", MODIFIED + ADDED),
                ("x/x1.txt", GitSummary::UNCHANGED),
                ("x/x2.txt", MODIFIED),
                ("x/y", GitSummary::CONFLICT),
                ("x/y/y1.txt", GitSummary::CONFLICT),
                ("x/y/y2.txt", GitSummary::UNCHANGED),
                ("x/z.txt", ADDED),
                ("z", ADDED),
                ("z/z1.txt", GitSummary::UNCHANGED),
                ("z/z2.txt", ADDED),
            ],
        );
    }

    #[gpui::test]
    async fn test_git_traversal_simple(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "a": {
                    "b": {
                        "c1.txt": "",
                        "c2.txt": "",
                    },
                    "d": {
                        "e1.txt": "",
                        "e2.txt": "",
                        "e3.txt": "",
                    }
                },
                "f": {
                    "no-status.txt": ""
                },
                "g": {
                    "h1.txt": "",
                    "h2.txt": ""
                },
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/.git")),
            &[
                ("a/b/c1.txt", StatusCode::Added.index()),
                ("a/d/e2.txt", StatusCode::Modified.index()),
                ("g/h2.txt", CONFLICT),
            ],
        );

        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let (repo_snapshots, worktree_snapshot) = project.read_with(cx, |project, cx| {
            (
                project.git_store().read(cx).repo_snapshots(cx),
                project.worktrees(cx).next().unwrap().read(cx).snapshot(),
            )
        });

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("", GitSummary::CONFLICT + MODIFIED + ADDED),
                ("g", GitSummary::CONFLICT),
                ("g/h2.txt", GitSummary::CONFLICT),
            ],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("", GitSummary::CONFLICT + ADDED + MODIFIED),
                ("a", ADDED + MODIFIED),
                ("a/b", ADDED),
                ("a/b/c1.txt", ADDED),
                ("a/b/c2.txt", GitSummary::UNCHANGED),
                ("a/d", MODIFIED),
                ("a/d/e2.txt", MODIFIED),
                ("f", GitSummary::UNCHANGED),
                ("f/no-status.txt", GitSummary::UNCHANGED),
                ("g", GitSummary::CONFLICT),
                ("g/h2.txt", GitSummary::CONFLICT),
            ],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("a/b", ADDED),
                ("a/b/c1.txt", ADDED),
                ("a/b/c2.txt", GitSummary::UNCHANGED),
                ("a/d", MODIFIED),
                ("a/d/e1.txt", GitSummary::UNCHANGED),
                ("a/d/e2.txt", MODIFIED),
                ("f", GitSummary::UNCHANGED),
                ("f/no-status.txt", GitSummary::UNCHANGED),
                ("g", GitSummary::CONFLICT),
            ],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("a/b/c1.txt", ADDED),
                ("a/b/c2.txt", GitSummary::UNCHANGED),
                ("a/d/e1.txt", GitSummary::UNCHANGED),
                ("a/d/e2.txt", MODIFIED),
                ("f/no-status.txt", GitSummary::UNCHANGED),
            ],
        );
    }

    #[gpui::test]
    async fn test_git_traversal_with_repos_under_project(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                "x": {
                    ".git": {},
                    "x1.txt": "foo",
                    "x2.txt": "bar"
                },
                "y": {
                    ".git": {},
                    "y1.txt": "baz",
                    "y2.txt": "qux"
                },
                "z": {
                    ".git": {},
                    "z1.txt": "quux",
                    "z2.txt": "quuux"
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/x/.git")),
            &[("x1.txt", StatusCode::Added.index())],
        );
        fs.set_status_for_repo(
            Path::new(path!("/root/y/.git")),
            &[
                ("y1.txt", CONFLICT),
                ("y2.txt", StatusCode::Modified.index()),
            ],
        );
        fs.set_status_for_repo(
            Path::new(path!("/root/z/.git")),
            &[("z2.txt", StatusCode::Modified.index())],
        );

        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let (repo_snapshots, worktree_snapshot) = project.read_with(cx, |project, cx| {
            (
                project.git_store().read(cx).repo_snapshots(cx),
                project.worktrees(cx).next().unwrap().read(cx).snapshot(),
            )
        });

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[("x", ADDED), ("x/x1.txt", ADDED)],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("y", GitSummary::CONFLICT + MODIFIED),
                ("y/y1.txt", GitSummary::CONFLICT),
                ("y/y2.txt", MODIFIED),
            ],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[("z", MODIFIED), ("z/z2.txt", MODIFIED)],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[("x", ADDED), ("x/x1.txt", ADDED)],
        );

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("x", ADDED),
                ("x/x1.txt", ADDED),
                ("x/x2.txt", GitSummary::UNCHANGED),
                ("y", GitSummary::CONFLICT + MODIFIED),
                ("y/y1.txt", GitSummary::CONFLICT),
                ("y/y2.txt", MODIFIED),
                ("z", MODIFIED),
                ("z/z1.txt", GitSummary::UNCHANGED),
                ("z/z2.txt", MODIFIED),
            ],
        );
    }

    fn init_test(cx: &mut gpui::TestAppContext) {
        zlog::init_test();

        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
    }

    #[gpui::test]
    async fn test_bump_mtime_of_git_repo_workdir(cx: &mut TestAppContext) {
        init_test(cx);

        // Create a worktree with a git directory.
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "a.txt": "",
                "b": {
                    "c.txt": "",
                },
            }),
        )
        .await;
        fs.set_head_and_index_for_repo(
            path!("/root/.git").as_ref(),
            &[("a.txt", "".into()), ("b/c.txt", "".into())],
        );
        cx.run_until_parked();

        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let (old_entry_ids, old_mtimes) = project.read_with(cx, |project, cx| {
            let tree = project.worktrees(cx).next().unwrap().read(cx);
            (
                tree.entries(true, 0).map(|e| e.id).collect::<Vec<_>>(),
                tree.entries(true, 0).map(|e| e.mtime).collect::<Vec<_>>(),
            )
        });

        // Regression test: after the directory is scanned, touch the git repo's
        // working directory, bumping its mtime. That directory keeps its project
        // entry id after the directories are re-scanned.
        fs.touch_path(path!("/root")).await;
        cx.executor().run_until_parked();

        let (new_entry_ids, new_mtimes) = project.read_with(cx, |project, cx| {
            let tree = project.worktrees(cx).next().unwrap().read(cx);
            (
                tree.entries(true, 0).map(|e| e.id).collect::<Vec<_>>(),
                tree.entries(true, 0).map(|e| e.mtime).collect::<Vec<_>>(),
            )
        });
        assert_eq!(new_entry_ids, old_entry_ids);
        assert_ne!(new_mtimes, old_mtimes);

        // Regression test: changes to the git repository should still be
        // detected.
        fs.set_head_for_repo(
            path!("/root/.git").as_ref(),
            &[("a.txt", "".into()), ("b/c.txt", "something-else".into())],
            "deadbeef",
        );
        cx.executor().run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));

        let (repo_snapshots, worktree_snapshot) = project.read_with(cx, |project, cx| {
            (
                project.git_store().read(cx).repo_snapshots(cx),
                project.worktrees(cx).next().unwrap().read(cx).snapshot(),
            )
        });

        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("", MODIFIED),
                ("a.txt", GitSummary::UNCHANGED),
                ("b/c.txt", MODIFIED),
            ],
        );
    }

    #[gpui::test]
    async fn test_git_traversal_inside_a_subfolder_of_a_repo(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/repo"),
            json!({
                ".git": {},
                "a.txt": "outside of the project",
                "packages": {
                    "app": {
                        "a.txt": "",
                        "b.txt": "",
                        "vendor": { ".git": {}, "a.txt": "", "b.txt": "" },
                        "vendored.txt": "",
                    },
                },
            }),
        )
        .await;
        fs.set_status_for_repo(
            Path::new(path!("/repo/.git")),
            &[
                ("a.txt", CONFLICT),
                ("packages/app/b.txt", StatusCode::Modified.index()),
                ("packages/app/vendored.txt", StatusCode::Added.index()),
            ],
        );
        fs.set_status_for_repo(
            Path::new(path!("/repo/packages/app/vendor/.git")),
            &[("a.txt", StatusCode::Added.index())],
        );

        let project = Project::test(fs, [path!("/repo/packages/app").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let (repo_snapshots, worktree_snapshot) = project.read_with(cx, |project, cx| {
            (
                project.git_store().read(cx).repo_snapshots(cx),
                project.worktrees(cx).next().unwrap().read(cx).snapshot(),
            )
        });
        check_git_statuses(
            &repo_snapshots,
            &worktree_snapshot,
            &[
                ("", MODIFIED + ADDED),
                ("a.txt", GitSummary::UNCHANGED),
                ("b.txt", MODIFIED),
                ("vendor", ADDED),
                ("vendor/a.txt", ADDED),
                ("vendor/b.txt", GitSummary::UNCHANGED),
                ("vendored.txt", ADDED),
            ],
        );
    }

    #[track_caller]
    fn check_git_statuses(
        repo_snapshots: &HashMap<RepositoryId, RepositorySnapshot>,
        worktree_snapshot: &worktree::Snapshot,
        expected_statuses: &[(&str, GitSummary)],
    ) {
        let mut traversal = GitTraversal::new(
            repo_snapshots,
            worktree_snapshot.traverse_from_path(true, true, false, RelPath::empty()),
        );
        let found_statuses = expected_statuses
            .iter()
            .map(|&(path, _)| {
                let git_entry = traversal
                    .find(|git_entry| git_entry.path.as_ref() == rel_path(path))
                    .unwrap_or_else(|| panic!("Traversal has no entry for {path:?}"));
                (path, git_entry.git_summary)
            })
            .collect::<Vec<_>>();
        pretty_assertions::assert_eq!(found_statuses, expected_statuses);
    }
}

mod git_worktrees {
    use fs::{FakeFs, Fs};
    use gpui::TestAppContext;
    use project::worktrees_directory_for_repo;
    use serde_json::json;
    use settings::SettingsStore;
    use std::path::{Path, PathBuf};
    use util::{path, paths::PathStyle};

    fn init_test(cx: &mut gpui::TestAppContext) {
        zlog::init_test();

        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
    }

    #[test]
    fn test_validate_worktree_directory() {
        let work_dir = Path::new("/code/my-project");

        // Valid: sibling
        assert!(worktrees_directory_for_repo(work_dir, "../worktrees", PathStyle::Unix).is_ok());

        // Valid: subdirectory
        assert!(
            worktrees_directory_for_repo(work_dir, ".git/zed-worktrees", PathStyle::Unix).is_ok()
        );
        assert!(worktrees_directory_for_repo(work_dir, "my-worktrees", PathStyle::Unix).is_ok());

        // Invalid: just ".." would resolve back to the working directory itself
        let err = worktrees_directory_for_repo(work_dir, "..", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("must not be \"..\""));

        // Invalid: ".." with trailing separators
        let err = worktrees_directory_for_repo(work_dir, "..\\", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("must not be \"..\""));
        let err = worktrees_directory_for_repo(work_dir, "../", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("must not be \"..\""));

        // Invalid: empty string would resolve to the working directory itself
        let err = worktrees_directory_for_repo(work_dir, "", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("must not be empty"));

        // Invalid: absolute path
        let err =
            worktrees_directory_for_repo(work_dir, "/tmp/worktrees", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("relative path"));

        // Invalid: "/" is absolute on Unix
        let err = worktrees_directory_for_repo(work_dir, "/", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("relative path"));

        // Invalid: "///" is absolute
        let err = worktrees_directory_for_repo(work_dir, "///", PathStyle::Unix).unwrap_err();
        assert!(err.to_string().contains("relative path"));

        // Invalid: escapes too far up
        let err = worktrees_directory_for_repo(work_dir, "../../other-project/wt", PathStyle::Unix)
            .unwrap_err();
        assert!(err.to_string().contains("outside"));
    }

    #[test]
    fn test_worktree_directory_uses_remote_path_style() {
        let work_dir = Path::new("/home/user/dev/lsp-tests");

        let directory =
            worktrees_directory_for_repo(work_dir, "../worktrees", PathStyle::Unix).unwrap();

        assert_eq!(
            directory,
            PathBuf::from("/home/user/dev/worktrees/lsp-tests")
        );
    }

    #[gpui::test]
    async fn test_new_worktree_paths_use_bare_repository_identity(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/zed"),
            json!({
                ".bare": {
                    "worktrees": {
                        "main": {
                            "commondir": "../..",
                        },
                    },
                },
                "main": {
                    ".git": "gitdir: /zed/.bare/worktrees/main",
                    "file.txt": "content",
                },
            }),
        )
        .await;

        let project = Project::test(fs, [path!("/zed/main").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let default_path = repository.read_with(cx, |repository, _| {
            repository
                .path_for_new_linked_worktree("plum-warbler", "../worktrees")
                .unwrap()
        });
        let repository_relative_path = repository.read_with(cx, |repository, _| {
            repository
                .path_for_new_linked_worktree("plum-warbler", "worktrees")
                .unwrap()
        });

        assert_eq!(
            default_path,
            PathBuf::from(path!("/worktrees/zed/plum-warbler/zed"))
        );
        assert_eq!(
            repository_relative_path,
            PathBuf::from(path!("/zed/worktrees/plum-warbler/zed"))
        );
    }

    #[gpui::test]
    async fn test_git_worktrees_list_and_create(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "content",
            }),
        )
        .await;

        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });

        let worktrees = cx
            .update(|cx| repository.update(cx, |repository, _| repository.worktrees()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(worktrees.len(), 1);
        assert_eq!(worktrees[0].path, PathBuf::from(path!("/root")));

        let worktrees_directory = PathBuf::from(path!("/root"));
        let worktree_1_directory = worktrees_directory.join("feature-branch");
        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "feature-branch".to_string(),
                        base_sha: Some("abc123".to_string()),
                    },
                    worktree_1_directory.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        cx.executor().run_until_parked();

        let worktrees = cx
            .update(|cx| repository.update(cx, |repository, _| repository.worktrees()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(worktrees.len(), 2);
        assert_eq!(worktrees[0].path, PathBuf::from(path!("/root")));
        assert_eq!(worktrees[1].path, worktree_1_directory);
        assert_eq!(
            worktrees[1].ref_name,
            Some("refs/heads/feature-branch".into())
        );
        assert_eq!(worktrees[1].sha.as_ref(), "abc123");

        let worktree_2_directory = worktrees_directory.join("bugfix-branch");
        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "bugfix-branch".to_string(),
                        base_sha: None,
                    },
                    worktree_2_directory.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        cx.executor().run_until_parked();

        // List worktrees — should now have main + two created
        let worktrees = cx
            .update(|cx| repository.update(cx, |repository, _| repository.worktrees()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(worktrees.len(), 3);

        let worktree_1 = worktrees
            .iter()
            .find(|worktree| worktree.ref_name == Some("refs/heads/feature-branch".into()))
            .expect("should find feature-branch worktree");
        assert_eq!(worktree_1.path, worktree_1_directory);

        let worktree_2 = worktrees
            .iter()
            .find(|worktree| worktree.ref_name == Some("refs/heads/bugfix-branch".into()))
            .expect("should find bugfix-branch worktree");
        assert_eq!(worktree_2.path, worktree_2_directory);
        assert_eq!(worktree_2.sha.as_ref(), "fake-sha");
    }

    #[gpui::test]
    async fn test_remove_worktree_removes_managed_parent_directories(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "content",
            }),
        )
        .await;

        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });

        let worktree_path = PathBuf::from(path!("/worktrees/root/feature/nested/root"));
        let worktree_parent = PathBuf::from(path!("/worktrees/root/feature/nested"));
        let worktree_intermediate_parent = PathBuf::from(path!("/worktrees/root/feature"));
        let worktree_base = PathBuf::from(path!("/worktrees/root"));

        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "feature/nested".to_string(),
                        base_sha: Some("abc123".to_string()),
                    },
                    worktree_path.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        assert!(Fs::is_dir(fs.as_ref(), &worktree_path).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_parent).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_intermediate_parent).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_base).await);

        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.remove_worktree(worktree_path.clone(), false)
            })
        })
        .await
        .unwrap()
        .unwrap();

        cx.executor().run_until_parked();

        assert!(!Fs::is_dir(fs.as_ref(), &worktree_path).await);
        assert!(!Fs::is_dir(fs.as_ref(), &worktree_parent).await);
        assert!(!Fs::is_dir(fs.as_ref(), &worktree_intermediate_parent).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_base).await);
    }

    #[gpui::test]
    async fn test_remove_worktree_uses_bare_repository_identity_for_managed_parent_directories(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/zed"),
            json!({
                ".bare": {
                    "worktrees": {
                        "main": {
                            "commondir": "../..",
                        },
                    },
                },
                "main": {
                    ".git": "gitdir: /zed/.bare/worktrees/main",
                    "file.txt": "content",
                },
            }),
        )
        .await;

        let project = Project::test(fs.clone(), [path!("/zed/main").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        let worktree_path = repository.read_with(cx, |repository, _| {
            repository
                .path_for_new_linked_worktree("feature/nested", "../worktrees")
                .unwrap()
        });
        let worktree_parent = PathBuf::from(path!("/worktrees/zed/feature/nested"));
        let worktree_intermediate_parent = PathBuf::from(path!("/worktrees/zed/feature"));
        let worktree_base = PathBuf::from(path!("/worktrees/zed"));

        assert_eq!(
            worktree_path,
            PathBuf::from(path!("/worktrees/zed/feature/nested/zed"))
        );

        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.create_worktree(
                    git::repository::CreateWorktreeTarget::NewBranch {
                        branch_name: "feature/nested".to_string(),
                        base_sha: Some("abc123".to_string()),
                    },
                    worktree_path.clone(),
                )
            })
        })
        .await
        .unwrap()
        .unwrap();

        assert!(Fs::is_dir(fs.as_ref(), &worktree_path).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_parent).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_intermediate_parent).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_base).await);

        cx.update(|cx| {
            repository.update(cx, |repository, _| {
                repository.remove_worktree(worktree_path.clone(), false)
            })
        })
        .await
        .unwrap()
        .unwrap();

        cx.executor().run_until_parked();

        assert!(!Fs::is_dir(fs.as_ref(), &worktree_path).await);
        assert!(!Fs::is_dir(fs.as_ref(), &worktree_parent).await);
        assert!(!Fs::is_dir(fs.as_ref(), &worktree_intermediate_parent).await);
        assert!(Fs::is_dir(fs.as_ref(), &worktree_base).await);
    }

    use crate::Project;
}

mod trust_tests {
    use collections::HashSet;
    use fs::FakeFs;
    use gpui::{BorrowAppContext, TestAppContext};
    use project::trusted_worktrees::*;

    use serde_json::json;
    use settings::SettingsStore;
    use util::path;

    use crate::Project;

    fn init_test(cx: &mut TestAppContext) {
        zlog::init_test();

        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.session.get_or_insert_default().trust_all_worktrees = Some(false);
                });
            });
        });
    }

    #[gpui::test]
    async fn test_repository_defaults_to_untrusted_without_trust_system(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": "hello",
            }),
        )
        .await;

        // Create project without trust system — repos should default to untrusted.
        let project = Project::test(fs, [path!("/project").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });

        repository.read_with(cx, |repo, _| {
            assert!(
                !repo.is_trusted(),
                "repository should default to untrusted when no trust system is initialized"
            );
        });
    }

    #[gpui::test]
    async fn test_multiple_repos_trust_with_single_worktree(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": "hello",
                "sub": {
                    ".git": {},
                    "b.txt": "world",
                },
            }),
        )
        .await;

        cx.update(|cx| {
            init(DbTrustedPaths::default(), cx);
        });

        let project =
            Project::test_with_worktree_trust(fs.clone(), [path!("/project").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
        let worktree_id = worktree_store.read_with(cx, |store, cx| {
            store.worktrees().next().unwrap().read(cx).id()
        });

        let repos = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .cloned()
                .collect::<Vec<_>>()
        });
        assert_eq!(repos.len(), 2, "should have two repositories");
        for repo in &repos {
            repo.read_with(cx, |repo, _| {
                assert!(
                    !repo.is_trusted(),
                    "all repos should be untrusted initially"
                );
            });
        }

        let trusted_worktrees = cx
            .update(|cx| TrustedWorktrees::try_get_global(cx).expect("trust global should be set"));
        trusted_worktrees.update(cx, |store, cx| {
            store.trust(
                &worktree_store,
                HashSet::from_iter([PathTrust::Worktree(worktree_id)]),
                cx,
            );
        });
        cx.executor().run_until_parked();

        for repo in &repos {
            repo.read_with(cx, |repo, _| {
                assert!(
                    repo.is_trusted(),
                    "all repos should be trusted after worktree is trusted"
                );
            });
        }
    }

    #[gpui::test]
    async fn test_repository_trust_restrict_trust_cycle(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "a.txt": "hello",
            }),
        )
        .await;

        cx.update(|cx| {
            project::trusted_worktrees::init(DbTrustedPaths::default(), cx);
        });

        let project =
            Project::test_with_worktree_trust(fs.clone(), [path!("/project").as_ref()], cx).await;
        cx.executor().run_until_parked();

        let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
        let worktree_id = worktree_store.read_with(cx, |store, cx| {
            store.worktrees().next().unwrap().read(cx).id()
        });

        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });

        repository.read_with(cx, |repo, _| {
            assert!(!repo.is_trusted(), "repository should start untrusted");
        });

        let trusted_worktrees = cx
            .update(|cx| TrustedWorktrees::try_get_global(cx).expect("trust global should be set"));

        trusted_worktrees.update(cx, |store, cx| {
            store.trust(
                &worktree_store,
                HashSet::from_iter([PathTrust::Worktree(worktree_id)]),
                cx,
            );
        });
        cx.executor().run_until_parked();

        repository.read_with(cx, |repo, _| {
            assert!(
                repo.is_trusted(),
                "repository should be trusted after worktree is trusted"
            );
        });

        trusted_worktrees.update(cx, |store, cx| {
            store.restrict(
                worktree_store.downgrade(),
                HashSet::from_iter([PathTrust::Worktree(worktree_id)]),
                cx,
            );
        });
        cx.executor().run_until_parked();

        repository.read_with(cx, |repo, _| {
            assert!(
                !repo.is_trusted(),
                "repository should be untrusted after worktree is restricted"
            );
        });

        trusted_worktrees.update(cx, |store, cx| {
            store.trust(
                &worktree_store,
                HashSet::from_iter([PathTrust::Worktree(worktree_id)]),
                cx,
            );
        });
        cx.executor().run_until_parked();

        repository.read_with(cx, |repo, _| {
            assert!(
                repo.is_trusted(),
                "repository should be trusted again after second trust"
            );
        });
    }
}

mod resolve_worktree_tests {
    use fs::FakeFs;
    use gpui::TestAppContext;
    use path::PathStyle;
    use project::{
        git_store::resolve_git_worktree_to_main_repo, linked_worktree_short_name,
        repo_identity_path,
    };
    use serde_json::json;
    use std::path::{Path, PathBuf};

    #[gpui::test]
    async fn test_resolve_git_worktree_to_main_repo(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        // Set up a main repo with a worktree entry
        fs.insert_tree(
            "/main-repo",
            json!({
                ".git": {
                    "worktrees": {
                        "feature": {
                            "commondir": "../../",
                            "HEAD": "ref: refs/heads/feature"
                        }
                    }
                },
                "src": { "main.rs": "" }
            }),
        )
        .await;
        // Set up a worktree checkout pointing back to the main repo
        fs.insert_tree(
            "/worktree-checkout",
            json!({
                ".git": "gitdir: /main-repo/.git/worktrees/feature",
                "src": { "main.rs": "" }
            }),
        )
        .await;

        let result =
            resolve_git_worktree_to_main_repo(fs.as_ref(), Path::new("/worktree-checkout")).await;
        assert_eq!(result, Some(PathBuf::from("/main-repo")));
    }

    #[gpui::test]
    async fn test_resolve_git_worktree_normal_repo_returns_none(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/repo",
            json!({
                ".git": {},
                "src": { "main.rs": "" }
            }),
        )
        .await;

        let result = resolve_git_worktree_to_main_repo(fs.as_ref(), Path::new("/repo")).await;
        assert_eq!(result, None);
    }

    #[gpui::test]
    async fn test_resolve_git_worktree_bare_repo_identity_path(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/monty/.bare",
            json!({
                "worktrees": {
                    "feature-a": {
                        "commondir": "../../",
                        "HEAD": "ref: refs/heads/feature-a"
                    }
                }
            }),
        )
        .await;
        fs.insert_tree(
            "/monty/feature-a",
            json!({
                ".git": "gitdir: /monty/.bare/worktrees/feature-a",
                "src": { "main.rs": "" }
            }),
        )
        .await;

        let result =
            resolve_git_worktree_to_main_repo(fs.as_ref(), Path::new("/monty/feature-a")).await;
        assert_eq!(result, Some(PathBuf::from("/monty")));
    }

    #[gpui::test]
    async fn test_resolve_git_worktree_no_git_returns_none(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/plain",
            json!({
                "src": { "main.rs": "" }
            }),
        )
        .await;

        let result = resolve_git_worktree_to_main_repo(fs.as_ref(), Path::new("/plain")).await;
        assert_eq!(result, None);
    }

    #[gpui::test]
    async fn test_resolve_git_worktree_nonexistent_returns_none(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());

        let result =
            resolve_git_worktree_to_main_repo(fs.as_ref(), Path::new("/does-not-exist")).await;
        assert_eq!(result, None);
    }

    #[test]
    fn test_repo_identity_path() {
        let examples = [
            // Normal checkout: `.git` starts with `.`, so parent is the worktree
            ("/home/bob/zed/.git", "/home/bob/zed"),
            // Bare clone named `.bare`: starts with `.`, so parent is the project dir
            ("/repos/project/.bare", "/repos/project"),
            // Bare clone with `.git` extension: does not start with `.`, kept as-is
            ("/repos/zed.git", "/repos/zed.git"),
            // Bare clone with arbitrary plain name: kept as-is
            ("/repos/project", "/repos/project"),
        ];
        for (common_dir, expected) in examples {
            assert_eq!(
                repo_identity_path(Path::new(common_dir), PathStyle::local()),
                Path::new(expected),
                "identity path for common_dir {common_dir:?} should be {expected:?}"
            );
        }
    }

    #[test]
    fn test_windows_remote_identity_path() {
        let examples = [
            (r"C:\Users\zed\.git", r"C:\Users\zed"),
            (r"C:\Users\project\.bare", r"C:\Users\project"),
            (r"C:\Users\zed.git", r"C:\Users\zed.git"),
            (r"C:\Users\zed", r"C:\Users\zed"),
        ];
        for (common_dir, expected) in examples {
            assert_eq!(
                repo_identity_path(Path::new(common_dir), PathStyle::Windows),
                Path::new(expected),
                "identity path for common_dir {common_dir:?} should be {expected:?}"
            );
        }
    }

    #[test]
    fn test_linked_worktree_short_name() {
        let examples = [
            (
                "/home/bob/zed",
                "/home/bob/worktrees/olivetti/zed",
                Some("olivetti".into()),
            ),
            ("/home/bob/zed", "/home/bob/zed2", Some("zed2".into())),
            (
                "/home/bob/zed",
                "/home/bob/worktrees/zed/selectric",
                Some("selectric".into()),
            ),
            ("/home/bob/zed", "/home/bob/zed", None),
        ];
        for (main_worktree_path, linked_worktree_path, expected) in examples {
            let short_name = linked_worktree_short_name(
                Path::new(main_worktree_path),
                Path::new(linked_worktree_path),
            );
            assert_eq!(
                short_name, expected,
                "short name for {linked_worktree_path:?}, linked worktree of {main_worktree_path:?}, should be {expected:?}"
            );
        }
    }
}

mod repository_activation_tests {
    use std::{
        path::{Path, PathBuf},
        sync::Arc,
    };

    use fs::{FakeFs, Fs, RemoveOptions};
    use gpui::{BorrowAppContext, Entity, TestAppContext};
    use serde_json::json;
    use settings::{LocalSettingsKind, LocalSettingsPath, SettingsStore};
    use util::{
        path,
        rel_path::{RelPath, rel_path},
    };

    use crate::{Project, ProjectPath};

    #[gpui::test]
    async fn test_deep_repositories_park_in_unmanaged_root(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "repo1": {
                    ".git": {},
                    "a.txt": ""
                },
                "nested": {
                    "deep": {
                        "repo2": {
                            ".git": {},
                            "src": {
                                "b.txt": ""
                            }
                        }
                    }
                }
            }),
        )
        .await;

        assert_repositories(
            &project,
            cx,
            &[path!("/root/repo1")],
            &[path!("/root/nested/deep/repo2")],
        );
        project.read_with(cx, |project, cx| {
            let worktree = project.worktrees(cx).next().unwrap().read(cx);
            assert_eq!(
                worktree
                    .entry_for_path(rel_path("nested/deep/repo2/src/b.txt"))
                    .map(|entry| entry.path.as_ref()),
                Some(rel_path("nested/deep/repo2/src/b.txt"))
            );
        });
    }

    #[gpui::test]
    async fn test_managed_root_never_parks(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                ".git": {},
                "vendor": {
                    "x": {
                        ".git": {},
                        "a.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(
            &project,
            cx,
            &[path!("/root"), path!("/root/vendor/x")],
            &[],
        );
    }

    #[gpui::test]
    async fn test_parked_repository_activates_on_buffer_open(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "nested": {
                    "outer": {
                        ".git": {},
                        "inner": {
                            ".git": {},
                            "a.txt": ""
                        },
                        "b.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(
            &project,
            cx,
            &[],
            &[
                path!("/root/nested/outer"),
                path!("/root/nested/outer/inner"),
            ],
        );

        let _buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/nested/outer/inner/a.txt"), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        assert_repositories(
            &project,
            cx,
            &[
                path!("/root/nested/outer"),
                path!("/root/nested/outer/inner"),
            ],
            &[],
        );
    }

    #[gpui::test]
    async fn test_parked_repository_activates_on_save_as(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "a": {
                    "repo": {
                        ".git": {},
                        "x.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[], &[path!("/root/a/repo")]);

        let buffer = project
            .update(cx, |project, cx| project.create_buffer(None, false, cx))
            .await
            .unwrap();
        let worktree_id = project.read_with(cx, |project, cx| {
            project.worktrees(cx).next().unwrap().read(cx).id()
        });
        project
            .update(cx, |project, cx| {
                project.save_buffer_as(
                    buffer,
                    ProjectPath {
                        worktree_id,
                        path: rel_path("a/repo/new.txt").into(),
                    },
                    cx,
                )
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/a/repo")], &[]);
    }

    #[gpui::test]
    async fn test_buffer_open_beyond_scan_horizon_activates_repository(cx: &mut TestAppContext) {
        init_test(cx);
        set_file_scan_depth(cx, 2);
        let (_fs, project) = build_project(
            cx,
            json!({
                "a": {
                    "b": {
                        "repo": {
                            ".git": {},
                            "src": {
                                "deep": {
                                    "f.txt": ""
                                },
                                "g.txt": ""
                            },
                            "docs": {
                                "h.txt": ""
                            }
                        }
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[], &[]);
        project.read_with(cx, |project, cx| {
            let worktree = project.worktrees(cx).next().unwrap().read(cx);
            assert_eq!(worktree.entry_for_path(rel_path("a/b/repo")), None);
        });

        let _buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/a/b/repo/src/deep/f.txt"), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/a/b/repo")], &[]);
        project.read_with(cx, |project, cx| {
            let worktree = project.worktrees(cx).next().unwrap().read(cx);
            for path in [
                "a/b/repo/src/deep/f.txt",
                "a/b/repo/src/g.txt",
                "a/b/repo/docs/h.txt",
            ] {
                assert_eq!(
                    worktree
                        .entry_for_path(rel_path(path))
                        .map(|entry| entry.path.as_ref()),
                    Some(rel_path(path))
                );
            }
        });
    }

    #[gpui::test]
    async fn test_project_settings_disable_parking(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "a": {
                    "repo": {
                        ".git": {},
                        "x.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[], &[path!("/root/a/repo")]);

        let worktree_id = project.read_with(cx, |project, cx| {
            project.worktrees(cx).next().unwrap().read(cx).id()
        });
        cx.update(|cx| {
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store
                    .set_local_settings(
                        worktree_id,
                        LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
                        LocalSettingsKind::Settings,
                        Some(r#"{ "file_scan_depth": 0 }"#),
                        cx,
                    )
                    .unwrap();
            });
        });
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/a/repo")], &[]);
    }

    #[gpui::test]
    async fn test_open_buffer_prevents_parking_late_discovered_repository(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, project) = build_project(
            cx,
            json!({
                "nested": {
                    "repo": {
                        "a.txt": ""
                    }
                }
            }),
        )
        .await;

        let _buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/nested/repo/a.txt"), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        fs.create_dir(Path::new(path!("/root/nested/repo/.git")))
            .await
            .unwrap();
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/nested/repo")], &[]);
    }

    #[gpui::test]
    async fn test_parked_repository_dropped_when_dot_git_removed(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, project) = build_project(
            cx,
            json!({
                "nested": {
                    "repo": {
                        ".git": {},
                        "a.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[], &[path!("/root/nested/repo")]);

        fs.remove_dir(
            Path::new(path!("/root/nested/repo/.git")),
            RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .unwrap();
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[], &[]);
    }

    #[gpui::test]
    async fn test_repository_shared_between_two_worktrees(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "nested": {
                    "repo": {
                        ".git": {},
                        "a.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[], &[path!("/root/nested/repo")]);

        let worktree = project
            .update(cx, |project, cx| {
                project.worktree_store().update(cx, |worktree_store, cx| {
                    worktree_store.create_worktree(path!("/root/nested/repo"), true, cx)
                })
            })
            .await
            .unwrap();
        worktree
            .read_with(cx, |worktree, _| {
                worktree.as_local().unwrap().scan_complete()
            })
            .await;
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/nested/repo")], &[]);

        project.update(cx, |project, cx| {
            project.git_store().update(cx, |git_store, cx| {
                git_store.activate_all_parked_repositories(cx);
            });
        });
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/nested/repo")], &[]);

        let second_worktree_id = worktree.read_with(cx, |worktree, _| worktree.id());
        project.update(cx, |project, cx| {
            project.worktree_store().update(cx, |worktree_store, cx| {
                worktree_store.remove_worktree(second_worktree_id, cx);
            })
        });
        drop(worktree);
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/nested/repo")], &[]);
    }

    #[gpui::test]
    async fn test_nested_repository_inside_active_repository_not_parked(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "x": {
                    ".git": {},
                    "vendor": {
                        "sub": {
                            ".git": {},
                            "f.txt": ""
                        }
                    }
                }
            }),
        )
        .await;

        assert_repositories(
            &project,
            cx,
            &[path!("/root/x"), path!("/root/x/vendor/sub")],
            &[],
        );
    }

    #[gpui::test]
    async fn test_active_repository_survives_file_scan_depth_tightening(cx: &mut TestAppContext) {
        init_test(cx);
        set_file_scan_depth(cx, 0);
        let (_fs, project) = build_project(
            cx,
            json!({
                "a": {
                    "repo": {
                        ".git": {},
                        "x.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[path!("/root/a/repo")], &[]);

        set_file_scan_depth(cx, 1);
        cx.executor().run_until_parked();

        assert_repositories(&project, cx, &[path!("/root/a/repo")], &[]);
        project.read_with(cx, |project, cx| {
            let worktree = project.worktrees(cx).next().unwrap().read(cx);
            assert_eq!(worktree.entry_for_path(rel_path("a/repo/x.txt")), None);
        });
    }

    #[gpui::test]
    async fn test_open_buffer_survives_file_scan_depth_tightening(cx: &mut TestAppContext) {
        init_test(cx);
        let (_fs, project) = build_project(
            cx,
            json!({
                "junk": {
                    "a": {
                        "b": {
                            "deep.txt": "content",
                            "sibling.txt": ""
                        }
                    }
                }
            }),
        )
        .await;

        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/junk/a/b/deep.txt"), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        let disk_state_before =
            buffer.read_with(cx, |buffer, _| buffer.file().unwrap().disk_state());

        set_file_scan_depth(cx, 1);
        cx.executor().run_until_parked();

        buffer.read_with(cx, |buffer, _| {
            assert_eq!(buffer.file().unwrap().disk_state(), disk_state_before);
        });
        project.read_with(cx, |project, cx| {
            let worktree = project.worktrees(cx).next().unwrap().read(cx);
            assert_eq!(
                worktree
                    .entry_for_path(rel_path("junk/a/b/deep.txt"))
                    .map(|entry| entry.path.as_ref()),
                Some(rel_path("junk/a/b/deep.txt"))
            );
        });
    }

    #[gpui::test]
    async fn test_git_init_at_root_activates_parked_repositories(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, project) = build_project(
            cx,
            json!({
                "nested": {
                    "repo": {
                        ".git": {},
                        "a.txt": ""
                    }
                }
            }),
        )
        .await;

        assert_repositories(&project, cx, &[], &[path!("/root/nested/repo")]);

        fs.create_dir(Path::new(path!("/root/.git"))).await.unwrap();
        cx.executor().run_until_parked();

        assert_repositories(
            &project,
            cx,
            &[path!("/root"), path!("/root/nested/repo")],
            &[],
        );
    }

    fn init_test(cx: &mut TestAppContext) {
        zlog::init_test();

        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
    }

    async fn build_project(
        cx: &mut TestAppContext,
        tree: serde_json::Value,
    ) -> (Arc<FakeFs>, Entity<Project>) {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(path!("/root"), tree).await;
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        (fs, project)
    }

    #[track_caller]
    fn assert_repositories(
        project: &Entity<Project>,
        cx: &mut TestAppContext,
        expected_active: &[&str],
        expected_parked: &[&str],
    ) {
        let (mut active, mut parked) = project.read_with(cx, |project, cx| {
            (
                project
                    .repositories(cx)
                    .values()
                    .map(|repository| repository.read(cx).work_directory_abs_path.to_path_buf())
                    .collect::<Vec<_>>(),
                project
                    .git_store()
                    .read(cx)
                    .parked_repositories()
                    .iter()
                    .map(|parked| parked.work_directory_abs_path().to_path_buf())
                    .collect::<Vec<_>>(),
            )
        });
        active.sort();
        parked.sort();
        assert_eq!(
            active,
            expected_active
                .iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            parked,
            expected_parked
                .iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        );
    }

    fn set_file_scan_depth(cx: &mut TestAppContext, depth: u32) {
        cx.update(|cx| {
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.project.worktree.file_scan_depth = Some(depth);
                });
            });
        });
    }
}

mod git_log_backend_tests {
    use std::{cell::Cell, path::Path, rc::Rc, sync::Arc};

    use fs::FakeFs;
    use git::{
        Oid,
        repository::{CommitData, InitialGraphCommitData, LogFilter, LogOrder, LogSource},
    };
    use git_console::{GitConsoleContentType, GitConsoleLine, MAX_CONSOLE_LINES};
    use gpui::{Entity, TestAppContext};
    use project::git_store::{GitStoreEvent, Repository};
    use serde_json::json;
    use settings::SettingsStore;
    use util::path;

    use crate::Project;

    fn init_test(cx: &mut TestAppContext) {
        zlog::init_test();

        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn oid(byte: u8) -> Oid {
        Oid::from_bytes(&[byte; 20]).unwrap()
    }

    fn graph_commit(sha: u8, parents: &[u8], ref_names: &[&str]) -> Arc<InitialGraphCommitData> {
        Arc::new(InitialGraphCommitData {
            sha: oid(sha),
            parents: parents.iter().map(|parent| oid(*parent)).collect(),
            ref_names: ref_names.iter().map(|name| (*name).into()).collect(),
            committer_timestamp: 0,
            dotted_parents: Default::default(),
        })
    }

    fn commit_data(sha: u8, parents: &[u8], author: &str, message: &str) -> (CommitData, bool) {
        let email = format!("{}@example.com", author.to_lowercase());
        (
            CommitData {
                sha: oid(sha),
                parents: parents.iter().map(|parent| oid(*parent)).collect(),
                author_name: author.to_string().into(),
                author_email: email.clone().into(),
                commit_timestamp: i64::from(sha),
                author_timestamp: i64::from(sha),
                committer_name: author.to_string().into(),
                committer_email: email.into(),
                committer_timestamp: i64::from(sha),
                subject: message.to_string().into(),
                message: message.to_string().into(),
            },
            false,
        )
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    async fn project_with_repository(
        cx: &mut TestAppContext,
    ) -> (Arc<FakeFs>, Entity<Project>, Entity<Repository>) {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "content",
            }),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().next().unwrap().clone()
        });
        (fs, project, repository)
    }

    fn filtered_graph_shape(
        repository: &Entity<Repository>,
        source: &LogSource,
        cx: &mut TestAppContext,
    ) -> Vec<(Oid, Vec<Oid>, Vec<Oid>)> {
        repository.update(cx, |repository, cx| {
            let response =
                repository.graph_data(source.clone(), LogOrder::DateOrder, 0..usize::MAX, cx);
            response
                .commits
                .iter()
                .map(|commit| {
                    (
                        commit.sha,
                        commit.parents.to_vec(),
                        commit.dotted_parents.to_vec(),
                    )
                })
                .collect()
        })
    }

    #[gpui::test]
    async fn test_git_store_filtered_graph_data_connects_matching_commits(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _project, repository) = project_with_repository(cx).await;
        let dot_git = Path::new(path!("/root/.git"));
        fs.set_graph_commits(
            dot_git,
            vec![
                graph_commit(10, &[11], &["HEAD -> main"]),
                graph_commit(11, &[12, 13], &[]),
                graph_commit(12, &[16], &[]),
                graph_commit(13, &[14], &["feature"]),
                graph_commit(14, &[15], &[]),
                graph_commit(15, &[16], &[]),
                graph_commit(16, &[17], &[]),
                graph_commit(17, &[], &[]),
            ],
        );
        fs.set_commit_data(
            dot_git,
            [
                commit_data(10, &[11], "Bob", "B4 after merge"),
                commit_data(11, &[12, 13], "Carol", "M1 merge feature"),
                commit_data(12, &[16], "Bob", "B3 main"),
                commit_data(13, &[14], "Alice", "A3 feature"),
                commit_data(14, &[15], "Bob", "B2 feature"),
                commit_data(15, &[16], "Alice", "A2 feature"),
                commit_data(16, &[17], "Bob", "B1 change"),
                commit_data(17, &[], "Alice", "A1 init"),
            ],
        );

        let by_alice = LogSource::Filtered(LogFilter {
            authors: vec!["Alice <alice@example.com>".into()],
            ..LogFilter::default()
        });
        filtered_graph_shape(&repository, &by_alice, cx);
        cx.executor().run_until_parked();
        assert_eq!(
            filtered_graph_shape(&repository, &by_alice, cx),
            vec![
                (oid(13), vec![oid(15)], vec![oid(15)]),
                (oid(15), vec![oid(17)], vec![oid(17)]),
                (oid(17), Vec::new(), Vec::new()),
            ],
            "hidden commits between Alice's commits become dotted parents so the graph stays connected"
        );

        let bob_on_feature = LogSource::Filtered(LogFilter {
            revisions: vec!["feature".into()],
            authors: vec!["Bob <bob@example.com>".into()],
            ..LogFilter::default()
        });
        filtered_graph_shape(&repository, &bob_on_feature, cx);
        cx.executor().run_until_parked();
        assert_eq!(
            filtered_graph_shape(&repository, &bob_on_feature, cx),
            vec![
                (oid(14), vec![oid(16)], vec![oid(16)]),
                (oid(16), Vec::new(), Vec::new()),
            ],
            "the branch filter limits the scope to commits reachable from feature"
        );
    }

    #[gpui::test]
    async fn test_git_store_console_lines_are_capped_cleared_and_announced(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let (fs, project, repository) = project_with_repository(cx).await;
        let git_store = project.read_with(cx, |project, _| project.git_store().clone());
        let console_updates = Rc::new(Cell::new(0));
        let _subscription = cx.update(|cx| {
            let console_updates = console_updates.clone();
            cx.subscribe(&git_store, move |_, event: &GitStoreEvent, _| {
                if matches!(event, GitStoreEvent::ConsoleUpdated) {
                    console_updates.set(console_updates.get() + 1);
                }
            })
        });
        let console_text = |cx: &mut TestAppContext| {
            git_store.read_with(cx, |git_store, _| {
                git_store
                    .console_lines()
                    .iter()
                    .map(GitConsoleLine::text)
                    .collect::<Vec<_>>()
            })
        };

        cx.update(|cx| repository.update(cx, |repository, _| repository.cherry_pick(vec![oid(1)])))
            .await
            .unwrap()
            .unwrap();
        cx.executor().run_until_parked();
        let lines = console_text(cx);
        assert!(
            lines
                .first()
                .is_some_and(|line| line.ends_with(&format!("] git cherry-pick {}", oid(1)))),
            "the cherry-pick command line reaches the project console first: {lines:?}"
        );
        assert!(console_updates.get() > 0);

        let sink = fs
            .with_git_state(Path::new(path!("/root/.git")), false, |state| {
                state.console.clone()
            })
            .unwrap()
            .unwrap();
        for index in 0..MAX_CONSOLE_LINES + 5 {
            sink.push(
                GitConsoleLine::from_message(
                    format!("line {index}"),
                    GitConsoleContentType::NormalOutput,
                )
                .unwrap(),
            );
        }
        cx.executor().run_until_parked();
        let lines = console_text(cx);
        assert_eq!(lines.len(), MAX_CONSOLE_LINES);
        assert_eq!(lines.first().map(String::as_str), Some("line 5"));
        assert_eq!(
            lines.last().cloned(),
            Some(format!("line {}", MAX_CONSOLE_LINES + 4))
        );

        let updates_before_clear = console_updates.get();
        git_store.update(cx, |git_store, cx| git_store.clear_console(cx));
        assert!(console_text(cx).is_empty());
        assert_eq!(console_updates.get(), updates_before_clear + 1);
    }
}

mod repository_operation_tests {
    use std::{
        cell::Cell,
        path::{Path, PathBuf},
        rc::Rc,
        sync::Arc,
        time::{Duration, Instant},
    };

    use anyhow::Result;
    use askpass::AskPassDelegate;
    use buffer_diff::{BufferDiff, DiffHunkSecondaryStatus};
    use fs::{FakeFs, Fs, RemoveOptions};
    use futures::channel::oneshot;
    use git::repository::{CommitOptions, Tag, repo_path};
    use gpui::{Entity, TestAppContext};
    use language::{Buffer, Point};
    use parking_lot::Mutex;
    use project::git_store::{GitStore, Repository, RepositoryEvent};
    use rpc::proto;
    use serde_json::json;
    use util::{path, test::TempTree};

    use crate::Project;

    fn committed_repository_with_file(root: &Path) -> PathBuf {
        let main_dir = crate::git_init(&root.join("main"));
        crate::git_add("a.txt", &main_dir);
        crate::git_commit("Initial commit", &main_dir);
        main_dir
    }

    #[gpui::test]
    #[allow(clippy::disallowed_methods)]
    async fn test_refused_forced_worktree_removal_keeps_files(cx: &mut TestAppContext) {
        crate::init_test(cx);
        cx.executor().allow_parking();
        let root = TempTree::new(json!({ "main": { "a.txt": "a\n" } }));
        let main_dir = committed_repository_with_file(root.path());
        let locked_dir = root.path().join("locked");
        crate::git_worktree_add("locked", &locked_dir, &main_dir);
        std::fs::write(locked_dir.join("unsaved.txt"), "work in progress\n").unwrap();
        let lock = crate::git_cmd(&main_dir)
            .args(["worktree", "lock"])
            .arg(&locked_dir)
            .output()
            .unwrap();
        assert!(lock.status.success());
        let (_project, _tree, repository) = crate::open_real_git_project(&main_dir, cx).await;

        let locked_removal = repository
            .update(cx, |repository, _| {
                repository.remove_worktree(locked_dir.clone(), true)
            })
            .await
            .unwrap();
        let main_removal = repository
            .update(cx, |repository, _| {
                repository.remove_worktree(main_dir.clone(), true)
            })
            .await
            .unwrap();

        assert!(locked_removal.is_err());
        assert!(main_removal.is_err());
        assert_eq!(
            std::fs::read_to_string(locked_dir.join("unsaved.txt")).ok(),
            Some("work in progress\n".to_string())
        );
        assert_eq!(
            std::fs::read_to_string(main_dir.join("a.txt")).ok(),
            Some("a\n".to_string())
        );
    }

    #[gpui::test]
    #[allow(clippy::disallowed_methods)]
    async fn test_forced_worktree_removal_keeps_a_folder_that_replaced_the_worktree(
        cx: &mut TestAppContext,
    ) {
        crate::init_test(cx);
        cx.executor().allow_parking();
        let root = TempTree::new(json!({ "main": { "a.txt": "a\n" } }));
        let main_dir = committed_repository_with_file(root.path());
        let replaced_dir = root.path().join("replaced");
        crate::git_worktree_add("replaced", &replaced_dir, &main_dir);
        std::fs::remove_dir_all(&replaced_dir).unwrap();
        std::fs::create_dir(&replaced_dir).unwrap();
        std::fs::write(replaced_dir.join("notes.txt"), "not a worktree\n").unwrap();
        let (_project, _tree, repository) = crate::open_real_git_project(&main_dir, cx).await;

        let removal = repository
            .update(cx, |repository, _| {
                repository.remove_worktree(replaced_dir.clone(), true)
            })
            .await
            .unwrap();

        let error = format!("{:#}", removal.expect_err("git should refuse the removal"));
        assert!(error.contains("validation failed"), "{error}");
        assert_eq!(
            std::fs::read_to_string(replaced_dir.join("notes.txt")).ok(),
            Some("not a worktree\n".to_string())
        );
    }

    #[gpui::test]
    #[allow(clippy::disallowed_methods)]
    async fn test_checkout_opened_through_symlink_is_not_its_own_linked_worktree(
        cx: &mut TestAppContext,
    ) {
        crate::init_test(cx);
        cx.executor().allow_parking();
        let root = TempTree::new(json!({ "main": { "a.txt": "a\n" } }));
        let root_path = std::fs::canonicalize(root.path()).unwrap();
        let main_dir = committed_repository_with_file(&root_path);
        let linked_dir = root_path.join("linked");
        crate::git_worktree_add("feature", &linked_dir, &main_dir);
        let link_dir = root_path.join("link");
        std::os::unix::fs::symlink(&main_dir, &link_dir).unwrap();

        let (_project, _tree, repository) = crate::open_real_git_project(&link_dir, cx).await;
        repository
            .update(cx, |repository, _| repository.barrier())
            .await
            .unwrap();

        let linked_worktree_paths = repository.read_with(cx, |repository, _| {
            repository
                .linked_worktrees()
                .iter()
                .map(|worktree| worktree.path.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(linked_worktree_paths, vec![linked_dir]);
    }

    #[gpui::test]
    async fn test_diffs_update_again_after_a_failed_index_write(cx: &mut TestAppContext) {
        crate::init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "one\nTWO\nthree\n",
            }),
        )
        .await;
        fs.set_head_and_index_for_repo(
            path!("/root/.git").as_ref(),
            &[("file.txt", "one\ntwo\nthree\n".into())],
        );
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/file.txt"), cx)
            })
            .await
            .unwrap();
        let uncommitted_diff = project
            .update(cx, |project, cx| {
                project.open_uncommitted_diff(buffer.clone(), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        fs.set_error_message_for_index_write(
            path!("/root/.git").as_ref(),
            Some("index is locked".into()),
        );
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let range =
            snapshot.anchor_before(Point::new(1, 0))..snapshot.anchor_before(Point::new(2, 0));
        project
            .update(cx, |project, cx| {
                let unstaged_diff = uncommitted_diff.read(cx).secondary_diff().unwrap();
                project.stage_hunks(buffer.clone(), unstaged_diff, vec![range], cx)
            })
            .unwrap();
        cx.executor().run_until_parked();

        buffer.update(cx, |buffer, cx| {
            buffer.edit([(buffer.len()..buffer.len(), "four\n")], None, cx);
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();

        let hunk_rows = uncommitted_diff.read_with(cx, |diff, cx| {
            let snapshot = buffer.read(cx).snapshot();
            diff.snapshot(cx)
                .hunks(&snapshot)
                .map(|hunk| hunk.range.start.row)
                .collect::<Vec<_>>()
        });
        assert_eq!(hunk_rows, vec![1, 3]);
    }

    #[gpui::test]
    async fn test_hunk_writes_wait_for_a_queued_whole_file_write(cx: &mut TestAppContext) {
        crate::init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "ONE\ntwo\nthree\nfour\nFIVE\n",
            }),
        )
        .await;
        fs.set_head_and_index_for_repo(
            path!("/root/.git").as_ref(),
            &[("file.txt", "one\ntwo\nthree\nfour\nfive\n".into())],
        );
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/file.txt"), cx)
            })
            .await
            .unwrap();
        let uncommitted_diff = project
            .update(cx, |project, cx| {
                project.open_uncommitted_diff(buffer.clone(), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();
        let repository =
            project.read_with(cx, |project, cx| project.active_repository(cx).unwrap());
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let first_line =
            snapshot.anchor_before(Point::new(0, 0))..snapshot.anchor_before(Point::new(1, 0));
        let index_text = || {
            fs.with_git_state(Path::new(path!("/root/.git")), false, |state| {
                state.index_contents.get(&repo_path("file.txt")).cloned()
            })
            .unwrap()
            .map(|contents| String::from_utf8(contents).unwrap())
        };

        let (release_queue, queue_held) = oneshot::channel::<()>();
        let held_job = repository.update(cx, |repository, _| {
            repository.send_job("hold", None, |_, _| async move {
                queue_held.await.ok();
            })
        });
        cx.executor().run_until_parked();
        let stage_file = repository.update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("file.txt")], cx)
        });
        cx.executor().run_until_parked();
        project
            .update(cx, |project, cx| {
                project.unstage_uncommitted_hunks(
                    buffer.clone(),
                    uncommitted_diff.clone(),
                    vec![first_line.clone()],
                    cx,
                )
            })
            .unwrap();
        cx.executor().run_until_parked();
        release_queue.send(()).unwrap();
        held_job.await.unwrap();
        stage_file.await.unwrap();
        cx.executor().run_until_parked();

        assert_eq!(
            index_text().as_deref(),
            Some("one\ntwo\nthree\nfour\nFIVE\n")
        );

        let (release_queue, queue_held) = oneshot::channel::<()>();
        let held_job = repository.update(cx, |repository, _| {
            repository.send_job("hold", None, |_, _| async move {
                queue_held.await.ok();
            })
        });
        cx.executor().run_until_parked();
        let unstage_file = repository.update(cx, |repository, cx| {
            repository.unstage_entries(vec![repo_path("file.txt")], cx)
        });
        cx.executor().run_until_parked();
        project
            .update(cx, |project, cx| {
                let unstaged_diff = uncommitted_diff.read(cx).secondary_diff().unwrap();
                project.stage_hunks(buffer.clone(), unstaged_diff, vec![first_line], cx)
            })
            .unwrap();
        cx.executor().run_until_parked();
        release_queue.send(()).unwrap();
        held_job.await.unwrap();
        unstage_file.await.unwrap();
        cx.executor().run_until_parked();

        assert_eq!(
            index_text().as_deref(),
            Some("ONE\ntwo\nthree\nfour\nfive\n")
        );
    }

    #[gpui::test]
    async fn test_staging_a_restored_deletion_before_the_diff_is_recalculated(
        cx: &mut TestAppContext,
    ) {
        crate::init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "one\nthree\nFOUR\nfive\n",
            }),
        )
        .await;
        fs.set_head_and_index_for_repo(
            path!("/root/.git").as_ref(),
            &[("file.txt", "one\ntwo\nthree\nfour\nfive\n".into())],
        );
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/file.txt"), cx)
            })
            .await
            .unwrap();
        let uncommitted_diff = project
            .update(cx, |project, cx| {
                project.open_uncommitted_diff(buffer.clone(), cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        project
            .update(cx, |project, cx| {
                buffer.update(cx, |buffer, cx| {
                    buffer.edit([(Point::new(1, 0)..Point::new(1, 0), "two\n")], None, cx);
                });
                let snapshot = buffer.read(cx).snapshot();
                let whole_file =
                    snapshot.anchor_before(Point::zero())..snapshot.anchor_after(snapshot.len());
                let unstaged_diff = uncommitted_diff.read(cx).secondary_diff().unwrap();
                project.stage_hunks(buffer.clone(), unstaged_diff, vec![whole_file], cx)
            })
            .unwrap();
        cx.executor().run_until_parked();

        let staged_text = fs
            .with_git_state(path!("/root/.git").as_ref(), false, |state| {
                state.index_contents.get(&repo_path("file.txt")).cloned()
            })
            .unwrap()
            .unwrap();
        assert_eq!(
            String::from_utf8(staged_text).unwrap(),
            "one\ntwo\nthree\nFOUR\nfive\n"
        );
    }

    struct ModifiedFile {
        fs: Arc<FakeFs>,
        project: Entity<Project>,
        repository: Entity<Repository>,
        buffer: Entity<Buffer>,
        uncommitted_diff: Entity<BufferDiff>,
    }

    impl ModifiedFile {
        #[expect(clippy::unwrap_used, reason = "Has to return an error")]
        async fn open(cx: &mut TestAppContext) -> Self {
            crate::init_test(cx);
            let fs = FakeFs::new(cx.background_executor.clone());
            fs.insert_tree(
                path!("/root"),
                json!({
                    ".git": {},
                    "file.txt": "ONE\ntwo\nthree\nfour\nFIVE\n",
                }),
            )
            .await;
            fs.set_head_and_index_for_repo(
                path!("/root/.git").as_ref(),
                &[("file.txt", "one\ntwo\nthree\nfour\nfive\n".into())],
            );
            let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
            cx.executor().run_until_parked();
            let buffer = project
                .update(cx, |project, cx| {
                    project.open_local_buffer(path!("/root/file.txt"), cx)
                })
                .await
                .unwrap();
            let uncommitted_diff = project
                .update(cx, |project, cx| {
                    project.open_uncommitted_diff(buffer.clone(), cx)
                })
                .await
                .unwrap();
            cx.executor().run_until_parked();
            let repository =
                project.read_with(cx, |project, cx| project.active_repository(cx).unwrap());
            Self {
                fs,
                project,
                repository,
                buffer,
                uncommitted_diff,
            }
        }

        fn hold_queue(&self, cx: &mut TestAppContext) -> oneshot::Sender<()> {
            let (release_queue, queue_held) = oneshot::channel::<()>();
            drop(self.repository.update(cx, |repository, _| {
                repository.send_job("hold", None, |_, _| async move {
                    queue_held.await.ok();
                })
            }));
            cx.executor().run_until_parked();
            release_queue
        }

        #[expect(clippy::unwrap_used, reason = "Has to return an error")]
        fn stage_row(&self, row: u32, cx: &mut TestAppContext) {
            self.project
                .update(cx, |project, cx| {
                    let snapshot = self.buffer.read(cx).snapshot();
                    let range = snapshot.anchor_before(Point::new(row, 0))
                        ..snapshot.anchor_before(Point::new(row + 1, 0));
                    let unstaged_diff = self.uncommitted_diff.read(cx).secondary_diff().unwrap();
                    project.stage_hunks(self.buffer.clone(), unstaged_diff, vec![range], cx)
                })
                .unwrap();
            cx.executor().run_until_parked();
        }

        #[expect(clippy::unwrap_used, reason = "Has to return an error")]
        fn unstage_row(&self, row: u32, cx: &mut TestAppContext) {
            self.project
                .update(cx, |project, cx| {
                    let snapshot = self.buffer.read(cx).snapshot();
                    let range = snapshot.anchor_before(Point::new(row, 0))
                        ..snapshot.anchor_before(Point::new(row + 1, 0));
                    project.unstage_uncommitted_hunks(
                        self.buffer.clone(),
                        self.uncommitted_diff.clone(),
                        vec![range],
                        cx,
                    )
                })
                .unwrap();
            cx.executor().run_until_parked();
        }

        fn commit(&self, cx: &mut TestAppContext) -> oneshot::Receiver<Result<()>> {
            self.repository.update(cx, |repository, cx| {
                let askpass = AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {});
                repository.commit(
                    "Change file".into(),
                    None,
                    CommitOptions::default(),
                    askpass,
                    cx,
                )
            })
        }

        #[expect(clippy::unwrap_used, reason = "Has to return an error")]
        fn committed_and_staged_text(&self) -> (String, String) {
            self.fs
                .with_git_state(Path::new(path!("/root/.git")), false, |state| {
                    let path = repo_path("file.txt");
                    (
                        String::from_utf8(state.head_contents[&path].clone()).unwrap(),
                        String::from_utf8(state.index_contents[&path].clone()).unwrap(),
                    )
                })
                .unwrap()
        }
    }

    #[gpui::test]
    async fn test_editing_after_staging_a_file_keeps_it_staged(cx: &mut TestAppContext) {
        let file = ModifiedFile::open(cx).await;
        file.fs.pause_events();
        file.repository
            .update(cx, |repository, cx| {
                repository.stage_entries(vec![repo_path("file.txt")], cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        file.buffer.update(cx, |buffer, cx| {
            buffer.edit([(Point::new(2, 0)..Point::new(2, 5), "THREE")], None, cx);
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();
        file.stage_row(2, cx);

        let (_, staged) = file.committed_and_staged_text();
        assert_eq!(staged, "ONE\ntwo\nTHREE\nfour\nFIVE\n");
    }

    #[gpui::test]
    async fn test_editing_after_staging_a_hunk_keeps_it_staged(cx: &mut TestAppContext) {
        let file = ModifiedFile::open(cx).await;
        file.fs.pause_events();
        file.stage_row(0, cx);
        cx.executor().run_until_parked();

        file.buffer.update(cx, |buffer, cx| {
            buffer.edit([(Point::new(2, 0)..Point::new(2, 5), "THREE")], None, cx);
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();
        file.stage_row(2, cx);
        cx.executor().run_until_parked();

        let (_, staged) = file.committed_and_staged_text();
        assert_eq!(staged, "ONE\ntwo\nTHREE\nfour\nfive\n");
    }

    #[gpui::test]
    async fn test_editing_between_the_reloads_of_two_staged_hunks_keeps_both(
        cx: &mut TestAppContext,
    ) {
        let file = ModifiedFile::open(cx).await;
        file.buffer.update(cx, |buffer, cx| {
            buffer.edit(
                [(Point::new(0, 0)..Point::new(0, 3), "a longer line")],
                None,
                cx,
            );
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();
        file.fs.pause_events();
        file.stage_row(0, cx);

        let release_queue = file.hold_queue(cx);
        file.fs.flush_events(file.fs.buffered_event_count());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();
        file.stage_row(4, cx);
        release_queue.send(()).unwrap();
        cx.executor().run_until_parked();
        let (_, staged) = file.committed_and_staged_text();
        assert_eq!(staged, "a longer line\ntwo\nthree\nfour\nFIVE\n");

        file.buffer.update(cx, |buffer, cx| {
            buffer.edit([(Point::new(2, 0)..Point::new(2, 5), "THREE")], None, cx);
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();
        file.stage_row(2, cx);

        let (_, staged) = file.committed_and_staged_text();
        assert_eq!(staged, "a longer line\ntwo\nTHREE\nfour\nFIVE\n");
    }

    #[gpui::test]
    async fn test_a_failed_save_does_not_freeze_the_diff_of_a_replaced_hunk_write(
        cx: &mut TestAppContext,
    ) {
        let file = ModifiedFile::open(cx).await;
        let path = Path::new(path!("/root/file.txt"));
        file.fs.pause_events();
        let release_queue = file.hold_queue(cx);
        file.stage_row(0, cx);
        file.buffer.update(cx, |buffer, cx| {
            buffer.edit([(Point::new(2, 0)..Point::new(2, 5), "THREE")], None, cx);
        });
        file.fs.remove_file(path, Default::default()).await.unwrap();
        file.fs.create_dir(path).await.unwrap();
        let stage_file = file.repository.update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("file.txt")], cx)
        });
        release_queue.send(()).unwrap();
        stage_file.await.unwrap_err();
        cx.executor().run_until_parked();

        file.buffer.update(cx, |buffer, cx| {
            buffer.edit([(Point::new(3, 0)..Point::new(3, 4), "FOUR")], None, cx);
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.executor().run_until_parked();

        let hunks = file.uncommitted_diff.read_with(cx, |diff, cx| {
            diff.snapshot(cx)
                .hunks(&file.buffer.read(cx).snapshot())
                .map(|hunk| (hunk.range, hunk.secondary_status))
                .collect::<Vec<_>>()
        });
        assert_eq!(
            hunks,
            vec![
                (
                    Point::new(0, 0)..Point::new(1, 0),
                    DiffHunkSecondaryStatus::HasSecondaryHunk
                ),
                (
                    Point::new(2, 0)..Point::new(5, 0),
                    DiffHunkSecondaryStatus::HasSecondaryHunk
                ),
            ]
        );
    }

    #[gpui::test]
    async fn test_commit_and_stage_all_follow_an_earlier_hunk_unstage(cx: &mut TestAppContext) {
        let file = ModifiedFile::open(cx).await;
        let release_queue = file.hold_queue(cx);
        let stage_file = file.repository.update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("file.txt")], cx)
        });
        cx.executor().run_until_parked();
        file.unstage_row(0, cx);
        let commit = file.commit(cx);
        let stage_all = file
            .repository
            .update(cx, |repository, cx| repository.stage_all(cx));
        cx.executor().run_until_parked();
        release_queue.send(()).unwrap();
        stage_file.await.unwrap();
        commit.await.unwrap().unwrap();
        stage_all.await.unwrap();
        cx.executor().run_until_parked();

        let (committed, staged) = file.committed_and_staged_text();
        assert_eq!(committed, "one\ntwo\nthree\nfour\nFIVE\n");
        assert_eq!(staged, "ONE\ntwo\nthree\nfour\nFIVE\n");
    }

    #[gpui::test]
    async fn test_commit_includes_a_hunk_staged_before_it(cx: &mut TestAppContext) {
        let file = ModifiedFile::open(cx).await;
        let release_queue = file.hold_queue(cx);
        file.stage_row(0, cx);
        let commit = file.commit(cx);
        file.stage_row(4, cx);
        release_queue.send(()).unwrap();
        commit.await.unwrap().unwrap();
        cx.executor().run_until_parked();

        let (committed, staged) = file.committed_and_staged_text();
        assert_eq!(committed, "ONE\ntwo\nthree\nfour\nfive\n");
        assert_eq!(staged, "ONE\ntwo\nthree\nfour\nFIVE\n");
    }

    #[derive(Default)]
    struct RecordingProtoClient {
        handler_set: Mutex<rpc::ProtoMessageHandlerSet>,
        sent: Mutex<Vec<proto::Envelope>>,
    }

    impl rpc::ProtoClient for RecordingProtoClient {
        fn request(
            &self,
            _: proto::Envelope,
            request_type: &'static str,
        ) -> futures::future::BoxFuture<'static, Result<proto::Envelope>> {
            Box::pin(async move { Err(anyhow::anyhow!("unexpected request {request_type}")) })
        }

        fn send(&self, envelope: proto::Envelope, _: &'static str) -> Result<()> {
            self.sent.lock().push(envelope);
            Ok(())
        }

        fn send_response(&self, envelope: proto::Envelope, _: &'static str) -> Result<()> {
            self.sent.lock().push(envelope);
            Ok(())
        }

        fn message_handler_set(&self) -> &Mutex<rpc::ProtoMessageHandlerSet> {
            &self.handler_set
        }

        fn is_via_collab(&self) -> bool {
            false
        }
    }

    #[gpui::test]
    async fn test_remote_diff_request_reads_the_index_after_staging(cx: &mut TestAppContext) {
        let file = ModifiedFile::open(cx).await;
        let recording_client = Arc::new(RecordingProtoClient::default());
        let client = rpc::AnyProtoClient::new(recording_client.clone());
        GitStore::init(&client);
        let git_store = file
            .project
            .read_with(cx, |project, _| project.git_store().clone());
        client.subscribe_to_entity(1, &git_store);

        file.fs.pause_events();
        file.repository
            .update(cx, |repository, cx| {
                repository.stage_entries(vec![repo_path("file.txt")], cx)
            })
            .await
            .unwrap();
        cx.executor().run_until_parked();

        let buffer_id = file
            .buffer
            .read_with(cx, |buffer, _| buffer.remote_id().to_proto());
        rpc::ProtoMessageHandlerSet::handle_message(
            &recording_client.handler_set,
            Box::new(proto::TypedEnvelope {
                sender_id: proto::PeerId::from_u64(0),
                original_sender_id: None,
                message_id: 1,
                payload: proto::OpenUncommittedDiff {
                    project_id: 1,
                    buffer_id,
                },
                received_at: Instant::now(),
            }),
            client,
            cx.to_async(),
        )
        .unwrap()
        .await
        .unwrap();

        let staged_text = recording_client
            .sent
            .lock()
            .iter()
            .find_map(|envelope| match &envelope.payload {
                Some(proto::envelope::Payload::OpenUncommittedDiffResponse(response)) => {
                    Some(response.staged_text.clone())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            staged_text.as_deref(),
            Some("ONE\ntwo\nthree\nfour\nFIVE\n")
        );
    }

    #[gpui::test]
    async fn test_tag_created_outside_the_app_reloads_ref_lists(cx: &mut TestAppContext) {
        crate::init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "file.txt": "content",
            }),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let repository =
            project.read_with(cx, |project, cx| project.active_repository(cx).unwrap());
        let ref_list_changes = Rc::new(Cell::new(0));
        let _subscription = cx.update(|cx| {
            let ref_list_changes = ref_list_changes.clone();
            cx.subscribe(&repository, move |_, event: &RepositoryEvent, _| {
                if matches!(event, RepositoryEvent::BranchListChanged) {
                    ref_list_changes.set(ref_list_changes.get() + 1);
                }
            })
        });

        fs.with_git_state(Path::new(path!("/root/.git")), true, |state| {
            state.tags.push(Tag {
                name: "v1.0".into(),
                commit_sha: "abc123".into(),
                object_sha: "abc123".into(),
            });
        })
        .unwrap();
        cx.executor().run_until_parked();

        assert_eq!(ref_list_changes.get(), 1);
    }

    #[gpui::test]
    async fn test_removing_the_active_repository_activates_a_remaining_one(
        cx: &mut TestAppContext,
    ) {
        crate::init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                ".git": {},
                "vendor": {
                    ".git": {},
                    "file.txt": "",
                },
            }),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
        cx.executor().run_until_parked();
        let nested_repository = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref()
                        == Path::new(path!("/root/vendor"))
                })
                .cloned()
                .unwrap()
        });
        nested_repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));

        fs.remove_dir(
            path!("/root/vendor/.git").as_ref(),
            RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .unwrap();
        cx.executor().run_until_parked();

        let active_work_directory = project.read_with(cx, |project, cx| {
            project
                .active_repository(cx)
                .map(|repository| repository.read(cx).work_directory_abs_path.clone())
        });
        assert_eq!(
            active_work_directory.as_deref(),
            Some(Path::new(path!("/root")))
        );
    }
}

mod committed_text_syntax_tests {
    use std::{cell::Cell, path::Path, rc::Rc};

    use buffer_diff::BufferDiff;
    use fs::{FakeFs, Fs as _, RemoveOptions};
    use gpui::{Entity, Subscription, TestAppContext};
    use language::{Buffer, PARSED_BYTES, rust_lang};
    use project::Project;
    use serde_json::json;
    use std::sync::Arc;
    use unindent::Unindent as _;
    use util::path;

    const GIT_DIRECTORY: &str = path!("/dir/.git");
    const FILE: &str = path!("/dir/main.rs");

    fn committed_text() -> String {
        "
        fn first() -> usize {
            let value = 1;
            value
        }

        fn second() -> usize {
            let other = 2;
            other
        }
        "
        .unindent()
    }

    fn changed_text() -> String {
        committed_text().replace("let value = 1;", "let value = 100;")
    }

    async fn open_project(
        file_text: &str,
        committed_text: &str,
        cx: &mut TestAppContext,
    ) -> (Arc<FakeFs>, Entity<Project>) {
        crate::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/dir"), json!({ ".git": {}, "main.rs": file_text }))
            .await;
        commit(&fs, committed_text);
        let project = Project::test(fs.clone(), [path!("/dir").as_ref()], cx).await;
        project.read_with(cx, |project, _| project.languages().add(rust_lang()));
        cx.run_until_parked();
        (fs, project)
    }

    fn commit(fs: &FakeFs, text: &str) {
        fs.set_head_and_index_for_repo(Path::new(GIT_DIRECTORY), &[("main.rs", text.to_string())]);
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    async fn open_buffer(project: &Entity<Project>, cx: &mut TestAppContext) -> Entity<Buffer> {
        project
            .update(cx, |project, cx| project.open_local_buffer(FILE, cx))
            .await
            .unwrap()
    }

    /// What an editor does for the marks in its gutter.
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    async fn open_display_diff(
        project: &Entity<Project>,
        buffer: &Entity<Buffer>,
        cx: &mut TestAppContext,
    ) -> Entity<BufferDiff> {
        let git_store = project.read_with(cx, |project, _| project.git_store().clone());
        git_store
            .update(cx, |git_store, cx| {
                git_store.open_display_diff(buffer.clone(), cx)
            })
            .await
            .unwrap()
    }

    fn hunk_count(
        diff: &Entity<BufferDiff>,
        buffer: &Entity<Buffer>,
        cx: &TestAppContext,
    ) -> usize {
        cx.read(|cx| {
            let buffer = buffer.read(cx).text_snapshot();
            diff.read(cx).snapshot(cx).hunks(&buffer).count()
        })
    }

    #[track_caller]
    fn assert_highlighted(diff: &Entity<BufferDiff>, committed_text: &str, cx: &TestAppContext) {
        cx.read(|cx| {
            let snapshot = diff.read(cx).snapshot(cx);
            let committed = snapshot.base_text();
            assert_eq!(committed.text(), committed_text);
            let layer = committed
                .syntax_layers()
                .next()
                .expect("the committed text has syntax");
            assert_eq!(layer.node().byte_range(), 0..committed_text.len());
            assert_eq!(layer.node().kind(), "source_file");
            assert!(!layer.node().has_error());
        });
    }

    /// Checks at every update of the diff that a change is never there before the syntax of the
    /// text it replaced, which would be drawn without colors first. Counts the updates with one.
    fn watch_changes(
        diff: &Entity<BufferDiff>,
        buffer: &Entity<Buffer>,
        cx: &mut TestAppContext,
    ) -> (Rc<Cell<usize>>, Subscription) {
        let updates = Rc::new(Cell::new(0));
        let subscription = cx.update(|cx| {
            let updates = updates.clone();
            let buffer = buffer.clone();
            cx.subscribe(diff, move |diff, _, cx| {
                let snapshot = diff.read(cx).snapshot(cx);
                if snapshot
                    .hunks(&buffer.read(cx).text_snapshot())
                    .next()
                    .is_some()
                {
                    assert!(
                        snapshot.base_text().syntax_layers().next().is_some(),
                        "a change is shown before the committed text has syntax"
                    );
                    updates.set(updates.get() + 1);
                }
            })
        });
        (updates, subscription)
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn replace(buffer: &Entity<Buffer>, old: &str, new: &str, cx: &mut TestAppContext) {
        buffer.update(cx, |buffer, cx| {
            let start = buffer.text().find(old).unwrap();
            buffer.edit([(start..start + old.len(), new)], None, cx);
        });
    }

    #[gpui::test]
    async fn test_committed_text_of_an_unchanged_file_is_not_parsed(cx: &mut TestAppContext) {
        let text = committed_text();
        let (_fs, project) = open_project(&text, &text, cx).await;
        PARSED_BYTES.set(0);
        let buffer = open_buffer(&project, cx).await;
        let diff = open_display_diff(&project, &buffer, cx).await;
        let (updates, _subscription) = watch_changes(&diff, &buffer, cx);
        cx.run_until_parked();

        assert_eq!(hunk_count(&diff, &buffer, cx), 0);
        assert_eq!(PARSED_BYTES.get(), text.len(), "only the file is parsed");

        // The first change doesn't have to wait for a parse either.
        PARSED_BYTES.set(0);
        replace(&buffer, "let value = 1;", "let value = 100;", cx);
        cx.run_until_parked();
        assert_eq!(hunk_count(&diff, &buffer, cx), 1);
        assert_highlighted(&diff, &text, cx);
        assert_eq!(
            PARSED_BYTES.get(),
            changed_text().len(),
            "only the changed file is parsed again"
        );
        assert!(updates.get() > 0);
    }

    #[gpui::test]
    async fn test_change_before_the_file_is_parsed(cx: &mut TestAppContext) {
        let text = committed_text();
        let (_fs, project) = open_project(&text, &text, cx).await;
        let buffer = open_buffer(&project, cx).await;
        buffer.update(cx, |buffer, cx| {
            // Parse it again in the background, so that it isn't ready below.
            buffer.set_sync_parse_timeout(None);
            buffer.set_language(None, cx);
            buffer.set_language_async(Some(rust_lang()), cx);
        });
        let diff = open_display_diff(&project, &buffer, cx).await;
        let (updates, _subscription) = watch_changes(&diff, &buffer, cx);
        replace(&buffer, "let value = 1;", "let value = 100;", cx);
        cx.run_until_parked();

        assert_eq!(hunk_count(&diff, &buffer, cx), 1);
        assert_highlighted(&diff, &text, cx);
        assert!(updates.get() > 0);
    }

    #[gpui::test]
    async fn test_committed_text_keeps_its_syntax_when_a_change_is_undone_and_made_again(
        cx: &mut TestAppContext,
    ) {
        let text = committed_text();
        for file_text in [text.clone(), changed_text()] {
            let (_fs, project) = open_project(&file_text, &text, cx).await;
            let buffer = open_buffer(&project, cx).await;
            let diff = open_display_diff(&project, &buffer, cx).await;
            let (updates, _subscription) = watch_changes(&diff, &buffer, cx);
            cx.run_until_parked();

            for _ in 0..2 {
                if buffer.read_with(cx, |buffer, _| buffer.text()) == text {
                    replace(&buffer, "let value = 1;", "let value = 100;", cx);
                    cx.run_until_parked();
                }
                assert_eq!(hunk_count(&diff, &buffer, cx), 1);
                assert_highlighted(&diff, &text, cx);

                replace(&buffer, "let value = 100;", "let value = 1;", cx);
                cx.run_until_parked();
                assert_eq!(hunk_count(&diff, &buffer, cx), 0);
                assert_highlighted(&diff, &text, cx);
            }
            assert!(updates.get() > 0);
        }
    }

    #[gpui::test]
    async fn test_committed_text_has_syntax_after_a_commit_and_a_checkout(cx: &mut TestAppContext) {
        let text = committed_text();
        for file_text in [text.clone(), changed_text()] {
            let (fs, project) = open_project(&file_text, &text, cx).await;
            let buffer = open_buffer(&project, cx).await;
            let diff = open_display_diff(&project, &buffer, cx).await;
            let (updates, _subscription) = watch_changes(&diff, &buffer, cx);
            cx.run_until_parked();

            commit(&fs, &file_text);
            cx.run_until_parked();
            assert_eq!(hunk_count(&diff, &buffer, cx), 0);

            let other_branch = file_text.replace("let other = 2;", "let other = 3;");
            commit(&fs, &other_branch);
            cx.run_until_parked();
            assert_eq!(hunk_count(&diff, &buffer, cx), 1);
            assert_highlighted(&diff, &other_branch, cx);

            commit(&fs, &file_text);
            cx.run_until_parked();
            assert_eq!(hunk_count(&diff, &buffer, cx), 0);

            replace(&buffer, "let other = 2;", "let other = 4;", cx);
            cx.run_until_parked();
            assert_eq!(hunk_count(&diff, &buffer, cx), 1);
            assert_highlighted(&diff, &file_text, cx);
            assert!(updates.get() > 0);
        }
    }

    #[gpui::test]
    async fn test_committed_text_has_syntax_when_the_file_is_deleted(cx: &mut TestAppContext) {
        let text = committed_text();
        let (fs, project) = open_project(&text, &text, cx).await;
        let buffer = open_buffer(&project, cx).await;
        let diff = open_display_diff(&project, &buffer, cx).await;
        let (updates, _subscription) = watch_changes(&diff, &buffer, cx);
        cx.run_until_parked();

        fs.remove_file(Path::new(FILE), RemoveOptions::default())
            .await
            .unwrap();
        cx.run_until_parked();
        buffer.update(cx, |buffer, cx| buffer.set_text("", cx));
        cx.run_until_parked();

        assert_eq!(hunk_count(&diff, &buffer, cx), 1);
        assert_highlighted(&diff, &text, cx);
        assert!(updates.get() > 0);
    }

    #[gpui::test]
    async fn test_view_of_an_unchanged_file_highlights_the_committed_text_at_once(
        cx: &mut TestAppContext,
    ) {
        let text = committed_text();
        for editor_is_open in [false, true] {
            let (_fs, project) = open_project(&text, &text, cx).await;
            let buffer = open_buffer(&project, cx).await;
            let _display_diff = if editor_is_open {
                Some(open_display_diff(&project, &buffer, cx).await)
            } else {
                None
            };
            // Side by side the committed text is visible without any change.
            let diff = project
                .update(cx, |project, cx| {
                    project.open_uncommitted_diff(buffer.clone(), cx)
                })
                .await
                .unwrap();
            assert_highlighted(&diff, &text, cx);
        }
    }
}
