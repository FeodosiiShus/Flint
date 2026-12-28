---
name: ship-change
description: >-
  Take a change in this repository from the first test to a merged pull request
  and a published app. Use for every task that changes code, scripts, CI or
  docs here, and whenever the task is about pushing, a pull request, red or slow
  CI, merging, releasing, "Build macOS", `script/publish-mac`, `script/ci-watch`
  or a macOS build that finds no runner, even if the user only says "fix this".
---

# Ship a change

The work is finished when the pull request is merged. The app is published once for all planned changes, see step 4. Don't stop earlier and don't ask in between.

Tests run in GitHub Actions, never on this machine, whether that is a Mac or a cloud container. The most to run here is a compile check of the crate you edit: `cargo check -p <crate> --tests` with the prefix from `AGENTS.md`.

## 1. Test, then code

1. Write the test that describes the behavior and commit it on its own.
2. For a bug, push that commit and open the pull request as a draft now. The test has to fail in CI for the reported reason. Write the fix while it runs.
3. Write the code and commit it.

Tests must run on Ubuntu, because the pull request checks do. If one can only run on macOS, add it to `[profile.macos]` in `.config/nextest.toml`.

If the app changes, raise `version` in `crates/zed/Cargo.toml` in the same pull request and run `cargo update --workspace --offline`. Each version can be published once.

## 2. Push and watch

A pull request that adds a tool or a script says in its description what was searched and tried and why this was chosen, see "Tools before scripts" in `AGENTS.md`.

Push the branch and open the pull request as a draft if there is none. While it is a draft, CI checks only the formatting and tests only the crates that it edits. The crates built on them, Clippy and the other checks run when it is ready.

| Step                 | On a Mac                         | In a cloud session                                                          |
| -------------------- | -------------------------------- | --------------------------------------------------------------------------- |
| Open a draft         | `gh pr create --draft`           | `gh api repos/FeodosiiShus/Flint/pulls -F draft=true -f base=main -f head=<branch> -f title=<title> -F body=@<file>` |
| Mark it as ready     | `gh pr ready <number>`           | `gh api -X POST repos/FeodosiiShus/Flint/pulls/<number>/ccr/ready_for_review` |
| Back to a draft      | `gh pr ready --undo <number>`    | `gh api -X POST repos/FeodosiiShus/Flint/pulls/<number>/ccr/convert_to_draft` |

Wait in the background:

```sh
script/ci-watch checks
```

It ends as soon as one job fails, and prints why. Don't wait for the other jobs:

1. Fix the cause. Look through the output for other failures, and fix everything that is known to be wrong before you push.
2. Commit, push once, and start `script/ci-watch checks` again. Every push cancels the run before it, and its jobs have to wait for a runner again.

Repeat until it reports `passed (draft checks only)`. Then finish everything that is still planned, such as documentation, and mark the pull request as ready. That starts the full checks for the same commit. Start `script/ci-watch checks` again and repeat until it reports `passed`. Checks that already passed for the same code are skipped.

If the full checks show that the change needs more than a small fix, turn the pull request back into a draft while you work on it. That cancels the full run.

The last lines name the commit, the run, its attempt and the next step. `replaced` means that the branch has a newer commit: there is nothing to fix in that run. To see where a branch stands at any moment, or whether a failure that GitHub reports is still current, use this instead of writing `gh api` queries:

```sh
script/ci-watch status [--ref <branch>]
```

- Never delete, ignore or weaken a test to get green, and don't re-run a job in the hope that it passes. If a test is flaky, find out why with the `gpui-test` skill.
- At most three full runs work at once, the others wait in a queue. A new push goes to its end, so don't push to a pull request that waits unless it has to change.
- While a pull request conflicts with `main`, GitHub starts no checks for it, not even after a push or when it is marked as ready. Don't wait: merge `origin/main` into the branch and push. `script/ci-watch checks` names the conflict.
- Don't run "Build macOS" for a single pull request. The exception is a change that can only be checked on a Mac: then run only the tests it needs. Cut `build-macos.yml` down to them in a temporary commit on the branch, run `script/ci-watch build --ref <branch>`, and take the commit out again before merging.

## 3. Merge

As soon as the full checks are green, merge without asking:

```sh
script/ci-watch merge <number>
```

It refuses unless the full checks passed for the latest commit, merged with the current `main`. If `main` has moved since, it compares the inputs of every check. When none is different it merges at once, otherwise it names the checks to repeat. Then only the pull request that is merged next takes in `main`: merge `origin/main` into the branch, push, and wait for `script/ci-watch checks`. The others wait for their turn, because every merge before theirs would make them repeat it. If several sessions work at the same time, whoever coordinates them says which one is next. The comparison needs the `script/ci-plan` of `main`, so run the command from a checkout of `origin/main` if it says so.

The checks of a draft never count, even when the commit is the same. Neither does a run that was started by hand, because it tests the branch without merging it into `main`. `.claude/settings.json` allows it without a prompt, but only as a command of its own, so don't chain it with others. Don't merge in another way, and never while a job is red, still running or cancelled.

The workflow "Performance" doesn't hold up a merge. While it is still running, `merge` says so and goes on. Then look at the run it names when it has finished:

- Green: nothing to do.
- Red before the merge: `merge` refuses. Fix the slowdown with the `gpui-bench` skill. If it is the price of a feature, write the numbers and the reason into the pull request and ask the user, who then merges it on GitHub.
- Red after the merge: fix it in the next pull request, before other work. Otherwise the slower numbers of `main` become what the next pull request is compared with.

Exit status 4 means that the pull request is merged, but `main` had moved in that moment and nothing has tested the combination: stop merging, and tell whoever coordinates.

## 4. Publish

Only when the app changed, and once from `main`, after everything planned for this version is merged. If other sessions still have open pull requests for it, leave the build to whoever coordinates them. In both cases the app is compiled once, the tests run on it, and that same DMG is released.

Before that, run `pipx run loq==0.2.0 tighten`. It lowers the numbers in `loq.toml` for the files that got shorter, so that they can't grow back. If it changes something, merge that with the last pull request of the version. `loq check` alone doesn't complain about a number that is too high.

| Where you work  | Command                 |
| --------------- | ----------------------- |
| On a Mac        | `script/publish-mac`    |
| Everywhere else | `script/ci-watch build` |

- `script/ci-watch build` starts "Build macOS" on `main`. If GitHub finds no Mac runner within 15 minutes, it gives the job up, and `ci-watch` starts the next attempt of the same run until there is one. The run ID stays the same and no place in a queue is lost, so don't cancel or start a second build. It takes over an hour, so run it in the background. If your shell ends it, go on with `script/ci-watch build --run <id>`.
- If a build or a test fails, nothing is published. Fix it in a new pull request, starting at step 1.
- If only the upload failed, run `script/publish-mac` again, or re-run the failed job in GitHub Actions. Both reuse the DMG that was already tested.

Then check the file that people download. The last command has to print 1 or more:

```sh
folder="$(mktemp -d)"
gh release download <tag> --pattern Flint-aarch64.dmg --dir "$folder"
hdiutil attach -nobrowse -readonly -mountpoint "$folder/image" "$folder/Flint-aarch64.dmg"
grep -caF "$(gh release view <tag> --json targetCommitish --jq .targetCommitish)" "$folder/image/Flint.app/Contents/MacOS/flint"
```

- `cli --version` and the version in Finder prove nothing: they come from `Info.plist`, which is right even around an old program.
- Look at the screenshots in `target/aarch64-apple-darwin/release/app-test` of the publish worktree, and compare them with what this version changed.
- Publishing doesn't update any Mac. Give the user the install command from the end of the output, and say that Flint has to be closed first.
- If the file is wrong, tell the user which versions are affected. Build the same commit again, check it as above, and replace the file with `gh release upload <tag> <dmg> --clobber`.

## Report

Give the pull request, the checks that passed, and the published version if you published one. If something couldn't be done, name the command and what blocked it.
