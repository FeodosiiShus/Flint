# Results of the test audit (temporary, not for main)

Run 51728929090. Every test below passed before anything was broken.
PASS: the test didn't notice the breakage. FAIL: it noticed it.
The breakages are in `script/experiment/reading_git_ui.py` and `run_agents.py` of commit 6a0ce7a.

Work left:

- git_ui: strengthen the tests that show PASS below. Not started. A breakage that a test was never
  about, or that doesn't change what the user sees, has to be sorted out by hand first.
- agents_window (commit 301fc9f): five of six strengthened tests notice their breakage now.
  `typing_in_a_session_does_not_draw_its_transcript` still doesn't: either the breakage doesn't stop
  the typing or the test doesn't notice. Not looked into.
- Ignored tests (commit 0e1c1e6): ready for a pull request, text below.
- `branch_picker.rs`: nothing calls `branch_picker::popover`, the entry to the old checkout mode.
  Remove that mode with its tests. `select_modal` and `select_popover` stay in use. Not started.

## Raw results

    READING opposite pane focus {'merge_tool_viewer_focus_opposite_pane_cycles_left_base_right': 'PASS'}
    READING clipboard empty selection {'test_diffing_clipboard_from_multibuffer_with_empty_selection': 'PASS'}
    READING solo diff excerpts {'test_new_hunk_is_shown_in_the_full_file': 'PASS', 'test_new_hunk_is_shown_among_changes_only': 'FAIL'}
    READING folder icon {'folder_rows_always_use_the_closed_folder_icon': 'PASS'}
    READING more menu {'every_action_past_the_first_two_is_kept_for_the_more_menu': 'PASS'}
    READING graph source {'test_serialized_state_roundtrip': 'PASS'}
    READING commit and push {'test_commit_and_push_without_a_commit_message_does_nothing': 'PASS'}
    READING undo below head {'a_commit_below_head_cannot_be_undone': 'PASS'}
    READING view stash {'test_view_stash_row_button_dismisses': 'FAIL'}
    READING clipboard selection {'test_diffing_clipboard_from_multibuffer_with_selection': 'PASS'}
    READING data holder {'the_data_holder_tracks_resolution_and_review_per_file': 'PASS'}
    READING row icon size {'row_icons_are_the_sixteen_pixel_intellij_size': 'PASS'}
    READING visible actions {'fewer_actions_than_the_visible_budget_are_all_kept': 'PASS'}
    READING graph search query {'test_git_graph_state_persists_across_serialization_roundtrip': 'PASS'}
    READING undo merge {'a_merge_commit_cannot_be_reverted_or_undone_from_the_menu': 'PASS'}
    READING amend {'test_amend': 'PASS'}
    READING simple conflicts fixture {'merge_tool_resolve_all_simple_conflicts_resolves_only_non_overlapping_files': 'PASS'}
    READING header inset {'popup_metrics_follow_the_intellij_new_ui_header_and_tree_rows': 'PASS'}
    READING message reload {'test_commit_message_not_reloaded_for_same_sha': 'PASS'}
    READING protected force push {'force_push_to_a_protected_branch_is_prohibited': 'PASS'}
    READING menu after reload {'a_menu_opened_before_new_commits_arrive_still_acts_on_its_commit': 'PASS'}
    READING clean buffer {'merge_tool_multi_file_preserves_clean_matching_buffer': 'PASS'}
    READING ref menu offset {'a_ref_menu_opens_two_pixels_inside_the_popup_right_edge': 'PASS'}
    READING history revision {'history_for_a_revision_starts_at_that_revision': 'PASS'}
    READING old picker delete {'test_delete_branch': 'PASS'}
    READING sorted conflicts {'resolver_shows_the_sorted_existing_conflicts_and_warns_when_they_remain': 'PASS'}
    READING delete shortcut {'the_delete_shortcut_deletes_the_selected_ref_only_when_delete_is_offered': 'PASS'}
    READING resolve order {'the_data_holder_prepares_models_once_and_resolves_them_automatically': 'PASS'}
    READING search cancel {'a_search_runs_off_the_ui_thread_and_a_newer_query_cancels_it': 'FAIL'}
    READING restore excerpts {'test_excerpts_splitting_after_restoring_the_middle_excerpt': 'PASS'}
    READING branch diff restore {'test_branch_diff': 'PASS'}
    READING graph data cleared {'test_initial_graph_data_not_cleared_on_initial_loading': 'PASS'}
    AGENTS old no changed files {'thread_updates_share_the_threads_diffs_instead_of_copying_them': 'PASS'}
    AGENTS old no keywords {'keyword_letters_come_in_text_order': 'PASS'}
    AGENTS old typing goes nowhere {'typing_in_a_session_does_not_draw_its_transcript': 'PASS'}
    AGENTS old no replayed message {'an_empty_replayed_user_chunk_adds_no_message': 'PASS'}
    AGENTS old plan ignored {'an_empty_todo_list_clears_the_plan': 'PASS'}
    AGENTS old title ignored {'only_claude_codes_words_and_tools_start_work_without_a_prompt': 'PASS'}
    AGENTS new no changed files {'thread_updates_share_the_threads_diffs_instead_of_copying_them': 'FAIL'}
    AGENTS new no keywords {'keyword_letters_come_in_text_order': 'FAIL'}
    AGENTS new typing goes nowhere {'typing_in_a_session_does_not_draw_its_transcript': 'PASS'}
    AGENTS new no replayed message {'an_empty_replayed_user_chunk_adds_no_message': 'FAIL'}
    AGENTS new plan ignored {'an_empty_todo_list_clears_the_plan': 'FAIL'}
    AGENTS new title ignored {'only_claude_codes_words_and_tools_start_work_without_a_prompt': 'FAIL'}

## Pull request text for the ignored tests

Three tests were ignored and so checked nothing. They run again.

- `test_joining_added_line_with_unmodified_line` (split diff): right after two lines are joined and before the diff is calculated again, it expected the spacers above the joined line. They stand below it, exactly where the last assertion of the same test expects them after the calculation, so the text doesn't jump. The first expectation is corrected, the last one is unchanged.
- `test_ignored_dirs_events` and `test_odd_events_for_ignored_dirs`: how many updates the first scan of a repository needs depends on when it sees the repository, so the tests now wait for the scan and only expect some update from it. What they are about is unchanged: a change inside an ignored folder must not cause an update.

**Measured in CI with the code broken on purpose, each run twice**

| Broken | Noticed |
| --- | --- |
| The spacer of a split diff stands one row too high | yes |
| Status event although no status of the changed paths changed | yes, by both |
| Status event on every full refresh | no |
| Nothing, 10 runs in a row, the two tests of ignored folders | all green |

The full refresh runs when `.git` itself changes. The two tests change only files in an ignored folder, so they don't check that a full refresh without changes stays silent.

