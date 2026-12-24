import subprocess
import sys
from pathlib import Path

CASES = [
    ("1 collapsed icon", "search", ["test_sets_collapsed_when_editor_fold_events_emitted", "test_collapse_state_syncs_after_manual_buffer_fold"],
     "crates/search/src/buffer_search.rs", "let (icon, tooltip_label) = if is_collapsed {", "let (icon, tooltip_label) = if !is_collapsed {"),
    ("2 collapsed state", "search", ["test_sets_collapsed_when_editor_fold_events_emitted", "test_collapse_state_syncs_after_manual_buffer_fold"],
     "crates/search/src/buffer_search.rs", ".map(|editor: Entity<Editor>| editor.read(cx).has_any_buffer_folded(cx))", ".map(|_: Entity<Editor>| false)"),
    ("3 autoscroll", "search", ["test_search_query_history_autoscroll"],
     "crates/search/src/buffer_search.rs", "                query_editor.request_autoscroll(Autoscroll::fit(), cx);\n            });\n            self.set_search_options", "            });\n            self.set_search_options"),
    ("6 usage retry", "agents_window", ["a_harness_is_asked_again", "usage_is_fetched_again_when_a_turn_finishes"],
     "crates/agents_window/src/agents_window.rs", "this.usage.update(cx, |usage, cx| usage.retry(harness, cx));", ""),
    ("6b usage retry, every test", "agents_window", None,
     "crates/agents_window/src/agents_window.rs", "this.usage.update(cx, |usage, cx| usage.retry(harness, cx));", ""),
    ("7 staged work", "git_ui", ["updating_by_merge_keeps_staged_work", "updating_by_rebase_keeps_staged_work"],
     "crates/git_ui/src/branch_operations/smart_operation.rs", "repository.stash_pop_with_index(Some(oid), cx)", "repository.stash_pop(Some(oid), cx)"),
    ("9 push without a remote", "git_ui", ["pushing_without_a_remote_keeps_the_dialog_and_does_nothing"],
     "crates/git_ui/src/branch_operations/push_dialog.rs", "choose_default_remote(&preferred_names, &all_names).map(SharedString::from);", "choose_default_remote(&preferred_names, &all_names).map(SharedString::from).or(Some(\"origin\".into()));"),
    ("10 kiro refusal", "agents_window", ["refused_sign_ins_wait_for_the_user"],
     "crates/agents_window/src/usage.rs", "let body = send(sources.http_client.as_ref(), request).await?;\n            Ok(parse_kiro_usage(&body)?)", "let body = send(sources.http_client.as_ref(), request).await.map_err(|error| UsageError::Failed(anyhow::anyhow!(\"{error}\")))?;\n            Ok(parse_kiro_usage(&body)?)"),
    ("11 cancel", "git_ui", ["cancelling_the_overwrite_question_keeps_the_branch"],
     "crates/git_ui/src/branch_operations/checkout.rs", "                    LocalCommitsAnswer::Cancel => return,\n                    LocalCommitsAnswer::Drop => {}\n                    LocalCommitsAnswer::Rebase => {\n                        let run = StepRun::rebase(\n                            &request.name", "                    LocalCommitsAnswer::Cancel => {}\n                    LocalCommitsAnswer::Drop => {}\n                    LocalCommitsAnswer::Rebase => {\n                        let run = StepRun::rebase(\n                            &request.name"),
]

REVISION = sys.argv[1]
results = []
for title, package, tests, path, old, new in CASES:
    file = Path(path)
    original = file.read_text()
    assert original.count(old) == 1, (title, original.count(old))
    file.write_text(original.replace(old, new))
    command = ["cargo", "nextest", "run", "--locked", "--profile", "ci", "--no-fail-fast", "-p", package, "--lib"]
    if tests:
        command += ["-E", " or ".join(f"test({name})" for name in tests)]
    for attempt in range(1 if tests is None else 2):
        process = subprocess.run(command, capture_output=True, text=True)
        output = process.stdout + process.stderr
        lines = [line for line in output.splitlines() if "FAIL [" in line or "Summary" in line or line.startswith("error")]
        results.append(f"READING {REVISION} {title}: exit {process.returncode}: {' | '.join(lines[:8])}")
        print(results[-1], flush=True)
    file.write_text(original)
