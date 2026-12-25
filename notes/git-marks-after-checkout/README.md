# Git marks after a checkout

Working notes for the next pull request (1.34.0). Not for `main`: remove this folder before the pull request.

## Problem

After `git checkout` the gutter shows wrong marks, often the whole file as changed, until Flint has read the new version from Git.

## Measured

Real Git 2.43 and real files, optimized build, Linux, 4 cores. The open file has 2000 lines and changes completely. "Wrong" is the time between the first wrong and the first right state.

| Command                              | Git itself | Repository    | Linked worktree |
| ------------------------------------ | ---------- | ------------- | --------------- |
| checkout, 1 file                     |            | 28, 37 ms     | 30, 36 ms       |
| checkout, 5000 files                 |            | 71, 84 ms     | 53, 115 ms      |
| checkout, 20 000 files, file read after Git was done | 461, 539 ms | 122 ms | 159 ms    |
| checkout, 20 000 files, file read while Git was running | 863, 554 ms | 2125 ms | 2301 ms |
| checkout that changes one line       |            | 17 to 37 ms   | 22 to 36 ms     |
| rebase of 4 commits without conflict |            | 0             | 0               |
| stash, stash pop, commit             |            | 0             | 0               |

- The rebase showed at least two extra states with 40 000 files, in one run in each kind of repository. It showed none with 0 or 20 000 files.
- `git reset --hard HEAD~1` after a commit showed one wrong line for about 200 ms. That came from a delay for shortened files that was removed before #119 was merged. Measure it again.
- The test scheduler runs all threads one after the other, and the two runs with 20 000 files ran at the same time. So the 2 seconds are too long for the app; how long it takes there is unknown. Nothing was measured on macOS.
- `check_invariants` of the test builds was switched off for the runs with 5000 files and more. With it, one checkout of 5000 files took 42 seconds.

Order in which Git writes, seen by polling: files, `index`, `HEAD`. Between the last two lie up to 5 ms. In a linked worktree `index.lock` and `HEAD` are in `.git/worktrees/<name>/`.

## Cause

Seen in the measurements: with a short checkout Git is done before Flint reads the file. The new text is compared at once, while the new version from Git is still being read.

## Plan

1. When a file is reloaded from disk while its repository is reading new versions (`reload_buffer_diff_bases` in `git_store.rs`), don't compare it yet. Compare it once, after they arrived, also if they didn't change.
2. Keep the old marks until then. Marks that disappear flicker too.
3. Limit the wait, 1 second as a first value, so that marks appear even if Git hangs or fails.
4. Marks while typing stay as they are. No use of `index.lock`: `git add` and `git commit` take it too, and it stays behind after a crash.
5. This doesn't solve a file that is read while Git is still running. Decide on that after a measurement with real threads.

Tests: checkout in a repository and in a linked worktree, a rebase of 3 to 5 commits that change the open file, a Git that never answers, and typing in the meantime. Count the states of the marks: no extra ones.

## Also open

A file that is read while a changed text is only half written loses the place on the screen. From reading the code, typed text is kept: it is put on top or becomes a conflict, and a save compares the file with what was read. No test covers this case.

## Measuring again

`live_reload_probe.rs` is an example for `crates/editor/examples`, run with `git <files> [wt]`, `positions`, `race`, `storm` or `speed`.
