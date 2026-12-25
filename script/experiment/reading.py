import subprocess
import sys
from pathlib import Path

CASES = [
    ("spacer one row too high", "editor", ["test_joining_added_line_with_unmodified_line"],
     "crates/editor/src/display_map/block_map.rs", "                Some((our_wrap, height))\n", "                Some((WrapRow(our_wrap.0.saturating_sub(1)), height))\n"),
    ("status event without a change", "project", ["test_ignored_dirs_events", "test_odd_events_for_ignored_dirs"],
     "crates/project/src/git_store.rs", "if conflicts_changed || statuses_by_path != this.snapshot.statuses_by_path {", "if conflicts_changed || true {"),
    ("status event for unchanged paths", "project", ["test_ignored_dirs_events", "test_odd_events_for_ignored_dirs"],
     "crates/project/src/git_store.rs", "                    if !changed_path_statuses.is_empty() {\n                        cx.emit(RepositoryEvent::StatusesChanged);", "                    if true {\n                        cx.emit(RepositoryEvent::StatusesChanged);"),
    ("nothing broken", "project", ["test_ignored_dirs_events", "test_odd_events_for_ignored_dirs", "test_git_status_postprocessing"],
     "crates/project/src/git_store.rs", "impl GitStore {", "impl GitStore {"),
]

REVISION = sys.argv[1]
results = []
for title, package, tests, path, old, new in CASES:
    file = Path(path)
    original = file.read_text()
    assert original.count(old) == 1, (title, original.count(old))
    file.write_text(original.replace(old, new))
    command = ["cargo", "nextest", "run", "--locked", "--profile", "ci", "--no-fail-fast", "-p", package, "--tests"]
    if tests:
        command += ["-E", " or ".join(f"test({name})" for name in tests)]
    for attempt in range(10 if title == 'nothing broken' else 2):
        process = subprocess.run(command, capture_output=True, text=True)
        output = process.stdout + process.stderr
        lines = [line for line in output.splitlines() if "FAIL [" in line or "Summary" in line or line.startswith("error")]
        results.append(f"READING {REVISION} {title}: exit {process.returncode}: {' | '.join(lines[:8])}")
        print(results[-1], flush=True)
    file.write_text(original)
