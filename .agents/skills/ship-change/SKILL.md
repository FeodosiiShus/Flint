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
2. For a bug, push that commit and open the pull request now. The test has to fail in CI for the reported reason. Write the fix while it runs.
3. Write the code and commit it.

Tests must run on Ubuntu, because the pull request checks do. If one can only run on macOS, add it to `[profile.macos]` in `.config/nextest.toml`.

If the app changes, raise `version` in `crates/zed/Cargo.toml` in the same pull request and run `cargo update --workspace --offline`. Each version can be published once.

## 2. Push and watch

A pull request that adds a tool or a script says in its description what was searched and tried and why this was chosen, see "Tools before scripts" in `AGENTS.md`.

Push the branch, open a pull request if there is none, and wait in the background:

```sh
script/ci-watch checks
```

It ends as soon as one job fails, and prints why. Don't wait for the other jobs:

1. Fix the cause. Look through the output for other failures that you can fix in the same push.
2. Commit, push, and start `script/ci-watch checks` again.

Repeat until it reports `passed`. A new push cancels the old run, and checks that already passed for the same code are skipped, so pushing early costs little.

The last lines name the commit, the run, its attempt and the next step. `replaced` means that the branch has a newer commit: there is nothing to fix in that run. To see where a branch stands at any moment, or whether a failure that GitHub reports is still current, use this instead of writing `gh api` queries:

```sh
script/ci-watch status [--ref <branch>]
```

- Never delete, ignore or weaken a test to get green, and don't re-run a job in the hope that it passes. If a test is flaky, find out why with the `gpui-test` skill.
- "No checks started" usually means a conflict with `main`. Merge `origin/main` into the branch and push.
- Don't run "Build macOS" for a single pull request. The exception is a change that can only be checked on a Mac: then run only the tests it needs. Cut `build-macos.yml` down to them in a temporary commit on the branch, run `script/ci-watch build --ref <branch>`, and take the commit out again before merging.

## 3. Merge

As soon as the checks are green, merge without asking:

```sh
script/ci-watch merge <number>
```

It refuses unless the checks of the latest commit passed. `.claude/settings.json` allows it without a prompt, but only as a command of its own, so don't chain it with others. Don't merge in another way, and never while a job is red, still running or cancelled.

## 4. Publish

Only when the app changed, and once from `main`, after everything planned for this version is merged. If other sessions still have open pull requests for it, leave the build to whoever coordinates them. In both cases the app is compiled once, the tests run on it, and that same DMG is released.

| Where you work  | Command                 |
| --------------- | ----------------------- |
| On a Mac        | `script/publish-mac`    |
| Everywhere else | `script/ci-watch build` |

- `script/ci-watch build` starts "Build macOS" on `main`. If GitHub finds no Mac runner within 15 minutes, it gives the job up, and `ci-watch` starts the next attempt of the same run until there is one. The run ID stays the same and no place in a queue is lost, so don't cancel or start a second build. It takes over an hour, so run it in the background. If your shell ends it, go on with `script/ci-watch build --run <id>`.
- If a build or a test fails, nothing is published. Fix it in a new pull request, starting at step 1.
- If only the upload failed, run `script/publish-mac` again, or re-run the failed job in GitHub Actions. Both reuse the DMG that was already tested.

## Report

Give the pull request, the checks that passed, and the published version if you published one. If something couldn't be done, name the command and what blocked it.
