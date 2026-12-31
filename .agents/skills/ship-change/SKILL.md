---
name: ship-change
description: >-
  Take a change in this repository from the first test to a merged pull request
  and a published app. Use for every task that changes code, scripts, CI or
  docs here, and whenever the task is about pushing, a pull request, red or slow
  CI, merging, releasing, "Build macOS", `script/publish-mac` or a macOS build
  that finds no runner, even if the user only says "fix this".
---

# Ship a change

Your part is finished when the change is pushed, its pull request is open and auto-merge is on. GitHub merges it when the checks are green. If they fail, you fix that and push again. The app is published once for all planned changes, see step 3. Don't ask in between.

The test suites run in GitHub Actions, never on this machine, whether that is a Mac or a cloud container. The most to run here is a compile check of the crate you edit, `cargo check -p <crate> --tests` with the prefix from `AGENTS.md`, the one test of step 1, and for a visual change the app (`ui-check` skill).

## 1. Test, then code

For a bug, the test is the proof that the issue exists:

1. Write only the test, from the report, not from a theory about the cause. It is the cheapest test that fails for the reported reason ("Which test" in the `gpui-test` skill): for an interaction, it takes the path a user takes and asserts what the user sees. Commit it on its own.
2. See it fail once for the reported reason, whichever way is faster, and write the fix at the same time:
   - The crate is already built here: `bash script/local-ci-tests -p <crate> <test>`.
   - Otherwise push the commit, open the pull request without auto-merge, and read the failure in the job that runs the test. This takes a few minutes. A push cancels the run, so push the fix after that job has failed.
3. In the background, start the subagent `test-checker`. Give it the text of the report, the file and name of the test, and the failure output. Not your theory and not the fix. Correct what it finds.
4. If the test passes, the issue isn't reproduced: don't fix anything. Get closer to the conditions of the report. If it still passes, tell whoever reported it, with the test as evidence.
5. Commit the fix. The same test, unchanged, has to pass. Put the failure output, or a link to the red run, into the pull request.

New behavior takes the same order: the test first, then the code. There the test fails because the behavior is missing, so add only the names it needs to compile.

A change without behavior to test, such as documentation, starts at step 2.

Tests must run on Ubuntu, because the pull request checks do. If one can only run on macOS, add it to `[profile.macos]` in `.config/nextest.toml`.

Don't touch `version` in `crates/zed/Cargo.toml`, see step 3.

## 2. Push and turn on auto-merge

Finish everything that is planned, including the documentation, push once, and open a normal pull request. A draft gets the same checks, but GitHub can't merge it. Then turn on auto-merge:

| Step                  | On a Mac                              | In a cloud session                                                                                     |
| --------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Open the pull request | `gh pr create`                        | `gh api repos/FeodosiiShus/Flint/pulls -f base=main -f head=<branch> -f title=<title> -F body=@<file>` |
| Turn on auto-merge    | `gh pr merge --auto --merge <number>` | `gh api -X PUT repos/FeodosiiShus/Flint/pulls/<number>/ccr/auto_merge -f merge_method=merge`           |
| Take it back          | `gh pr merge --disable-auto <number>` | `gh api -X DELETE repos/FeodosiiShus/Flint/pulls/<number>/ccr/auto_merge`                              |

GitHub merges the pull request as soon as "Checks result" is green for its latest commit. There is no queue and no turn to wait for, and the branch doesn't have to contain the newest `main`. If GitHub answers that auto-merge isn't allowed or the pull request is already in a clean state, merge it yourself once "Checks result" is green: `gh pr merge --merge <number>`, in a cloud session `gh api -X PUT repos/FeodosiiShus/Flint/pulls/<number>/merge -f sha=<latest commit>`. Never use `--admin`.

A pull request that adds a tool or a script says in its description what was searched and tried and why this was chosen, see "Tools before scripts" in `AGENTS.md`.

Then start the next task, or end your turn. To be woken by the result, watch the run of the workflow "Checks" in the background, and only that one. `gh pr checks --watch` also waits for "Performance", which takes much longer. A Claude session in the cloud can subscribe to the pull request instead.

```sh
gh run list --workflow checks.yml --branch <branch> --limit 1
gh run watch <run id> --exit-status
```

Once the pull request is merged, that change is done. Nothing that still runs for it, such as "Performance" or "Mutants", is a reason to wait or to come back.

When a check fails:

1. Read the reason: `gh run view <run id> --log-failed`. If the run is of an older commit than the latest one of the branch, ignore it: a push replaced it.
2. Fix everything that is known to be wrong and push once. Auto-merge stays on, and checks that already passed for the same code are skipped.

- Never delete, ignore or weaken a test to get green, and don't re-run a job in the hope that it passes. If a test is flaky, find out why with the `gpui-test` skill.
- While a pull request conflicts with `main`, GitHub starts no checks for it, not even after a push. Merge `origin/main` into the branch and push.
- Never remove or weaken a rule, a limit or a check to get green. A pull request that does this without its task asking for it isn't merged, whoever wrote it: change the code instead.
- `warm-cache.yml` builds `main` after every merge. If it fails because two pull requests don't fit together, fix `main` before any other work.
- Never wait for the workflow "Performance", neither before a merge nor after it. If you hear that it is red, finish what you are doing first. Then fix the slowdown with the `gpui-bench` skill, in the same pull request or in a new one if that is merged. If the slowdown is the price of a feature, write the numbers and the reason into the pull request and tell the user.
- Don't run "Build macOS" for a single pull request. The exception is a change that can only be checked on a Mac: then run only the tests it needs. Cut `build-macos.yml` down to them in a temporary commit on the branch, run the workflow on that branch, and take the commit out again before you turn on auto-merge.

## 3. Publish

Only when the app changed, and once from `main`, after everything planned for this version is merged. If other sessions still have open pull requests for it, leave the build to whoever coordinates them. In both cases the app is compiled once, the tests run on it, and that same DMG is released.

The last pull request before publishing raises `version` in `crates/zed/Cargo.toml`, runs `cargo update --workspace --offline`, and runs `pipx run loq==0.2.0 tighten`, which lowers the numbers in `loq.toml` for files that got shorter. Each version can be published once.

Before you publish, look once at the red "Performance" runs since the last version: `gh run list --workflow performance.yml --status failure`. Fix a slowdown that is in `main` first, unless it is intended. Don't wait for runs that haven't finished.

On a Mac run `script/publish-mac`. Everywhere else start the workflow "Build macOS" on `main` and watch it in the background. It takes over an hour:

```sh
gh workflow run build-macos.yml --ref main
gh run list --workflow build-macos.yml --limit 1
gh run watch <run id> --exit-status
```

- If GitHub finds no Mac runner within 15 minutes, it gives the job up without a single step. Start the failed jobs of the same run again until there is a runner: `gh run rerun <run id> --failed`, in a cloud session `gh api -X POST repos/FeodosiiShus/Flint/actions/runs/<run id>/rerun-failed-jobs`. Don't cancel the run or start a second one.
- If a build or a test fails, nothing is published. Fix it in a new pull request, starting at step 1.
- If only the upload failed, run `script/publish-mac` again, or re-run the failed job in GitHub Actions. Both reuse the DMG that was already tested.

Then check the file that people download. The last command has to print 1 or more. On a Mac:

```sh
folder="$(mktemp -d)"
gh release download <tag> --pattern Flint-aarch64.dmg --dir "$folder"
hdiutil attach -nobrowse -readonly -mountpoint "$folder/image" "$folder/Flint-aarch64.dmg"
grep -caF "$(gh release view <tag> --json targetCommitish --jq .targetCommitish)" "$folder/image/Flint.app/Contents/MacOS/flint"
```

In a cloud session, where `gh release` and `hdiutil` don't work:

```sh
folder="$(mktemp -d)"
releases=repos/FeodosiiShus/Flint/releases
file="$(gh api "$releases/tags/<tag>" --jq '.assets[] | select(.name == "Flint-aarch64.dmg").id')"
gh api -H "Accept: application/octet-stream" "$releases/assets/$file" > "$folder/Flint-aarch64.dmg"
7z x -y -o"$folder" "$folder/Flint-aarch64.dmg" Flint.app/Contents/MacOS/flint
grep -caF "$(gh api "$releases/tags/<tag>" --jq .target_commitish)" "$folder/Flint.app/Contents/MacOS/flint"
```

- `cli --version` and the version in Finder prove nothing: they come from `Info.plist`, which is right even around an old program.
- Look at the screenshots and compare them with what this version changed. `script/publish-mac` leaves them in `target/aarch64-apple-darwin/release/app-test` of the publish worktree, "Build macOS" in the artifact `flint-macos-screenshots`: `gh run download <run id> --name flint-macos-screenshots --dir "$folder"`. If the network of a cloud session doesn't allow the download, give the user the link of the run and say that nobody has looked at them yet.
- Publishing doesn't update any Mac. Give the user the install command from the end of the output, and say that Flint has to be closed first.
- If the file is wrong, tell the user which versions are affected. GitHub doesn't let anyone replace the file of a published release, so raise the version and publish again.

## Report

Give the pull request, whether it is merged or waits for its checks with auto-merge on, and the published version if you published one. If something couldn't be done, name the command and what blocked it.
