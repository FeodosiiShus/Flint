import subprocess
import sys
from pathlib import Path

CASES = [
    ("9 push without a remote", "git_ui", ["pushing_without_a_remote_keeps_the_dialog_and_does_nothing"],
     "crates/git_ui/src/branch_operations/push_dialog.rs", "choose_default_remote(&preferred_names, &all_names).map(SharedString::from);", "choose_default_remote(&preferred_names, &all_names).map(SharedString::from).or(Some(\"origin\".into()));"),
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
