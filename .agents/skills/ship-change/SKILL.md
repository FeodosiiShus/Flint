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

For a bug, the test is the proof that the issue exists:

1. Write only the test, from the report, not from a theory about the cause. It takes the path a user takes and asserts what the user sees. Commit it on its own.
2. Push that commit alone and open the pull request as a draft. CI has to fail in that test for the reported reason. Don't push the fix before the job that runs the test has finished: a push cancels the run, and the proof is lost. You may write the fix meanwhile.
3. If the test passes, the issue isn't reproduced: don't fix anything. Get closer to the conditions of the report. If it still passes, tell whoever reported it, with the test as evidence.
4. Start the subagent `test-checker`. Give it the text of the report, the file and name of the test, and the failure output copied from CI. Not your theory and not the fix. Correct what it finds. If the test changed, see it fail in CI again.
5. Commit the fix and push it. The same test, unchanged, has to pass. The pull request links the red run and the green run.

New behavior takes the same order: the test first, red in CI, checked by `test-checker`, then the code. There the test fails because the behavior is missing, so add only the names it needs to compile.

Tests must run on Ubuntu, because the pull request checks do. If one can only run on macOS, add it to `[profile.macos]` in `.config/nextest.toml`.

Don't touch `version` in `crates/zed/Cargo.toml`, see step 4.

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
- While a pull request conflicts with `main`, GitHub starts no checks for it, not even after a push or when it is marked as ready. Don't wait: merge `origin/main` into the branch and push. `script/ci-watch checks` names the conflict.
- Don't run "Build macOS" for a single pull request. The exception is a change that can only be checked on a Mac: then run only the tests it needs. Cut `build-macos.yml` down to them in a temporary commit on the branch, run `script/ci-watch build --ref <branch>`, and take the commit out again before merging.

## 3. Merge

As soon as the full checks are green, merge without asking, from a checkout of `origin/main` and in the background. The commands leave the checkout on a detached HEAD, so push your branch first:

```sh
git fetch origin main && git checkout --detach origin/main
script/ci-watch merge <number>
```

It merges at once, or puts the pull request into the merge queue and waits: what waits is checked together and merged. So don't merge `main` into the branch because it moved, and don't wait for a turn. Keep the command running. If it ends early, start it again. A push or turning the pull request back into a draft takes it out.

- Exit status 0: merged.
- Exit status 1: not merged, and it says why. Switch back to your branch, fix that, push, get the full checks green, and run it again. Merge `origin/main` into the branch only for a conflict or when it says so, as when it changes a workflow of the checks and lacks the newer ones of `main`.
- Exit status 4: merged, but `main` differs from what was tested. Stop merging and tell whoever coordinates, else the user.

The checks of a draft never count, and neither does a run that was started by hand. `.claude/settings.json` allows the command without a prompt, but only on its own, so don't chain it with others. Don't merge in another way.

The workflow "Performance" doesn't hold up a merge. While it is still running, `merge` says so and goes on. Then look at the run it names when it has finished:

- Green: nothing to do.
- Red before the merge: `merge` refuses. Fix the slowdown with the `gpui-bench` skill. If it is the price of a feature, write the numbers and the reason into the pull request and ask the user, who then merges it on GitHub.
- Red after the merge: fix it in the next pull request, before other work. Otherwise the slower numbers of `main` become what the next pull request is compared with.

## 4. Publish

Only when the app changed, and once from `main`, after everything planned for this version is merged. If other sessions still have open pull requests for it, leave the build to whoever coordinates them. In both cases the app is compiled once, the tests run on it, and that same DMG is released.

The last pull request before publishing raises `version` in `crates/zed/Cargo.toml`, runs `cargo update --workspace --offline`, and runs `pipx run loq==0.2.0 tighten`, which lowers the numbers in `loq.toml` for files that got shorter. Each version can be published once.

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
- If the file is wrong, tell the user which versions are affected. GitHub doesn't let anyone replace the file of a published release, so raise the version and publish again.

## Report

Give the pull request, the checks that passed, and the published version if you published one. If something couldn't be done, name the command and what blocked it.
