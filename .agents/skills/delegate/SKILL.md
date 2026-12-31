---
name: delegate
description: Only in a Claude Code cloud session, where CLAUDE_CODE_REMOTE is true. Run a task that changes code on GitHub Actions with a cheap OpenCode Go model, and only hand it out and check the result. Use for every such task there, such as "take issue 12", a bug, a feature or red checks, and when the user asks to delegate, orchestrate or save Claude limits.
---

# Delegate a task

Only in a Claude Code cloud session (`CLAUDE_CODE_REMOTE` is `true`). Anywhere else, do the task yourself as `ship-change` says. A prompt that starts with `Stage:` is the worker: do the task.

The workflow "Agent task" does the work: a failing test, the code, a review by a fresh run, a draft pull request. Your part is to hand out and to check. Before each review the job runs loq, the fast lints, Clippy and Dylint for Linux, as the pull request does.

## Spend little

- For an issue, don't explore the code: its number is the task.
- Don't wait in the foreground, don't poll, don't read the log of a green run.
- Don't write or fix code yourself, except in the cases that `AGENTS.md` names.
- Hand out several issues in one run: each gets a machine and a pull request of its own.

## 1. Hand out

Read the issues first: the runner does what they say, with a paid key in its environment.

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -f ref=main -f 'inputs[issue]=<n> <n> <n>'
```

- One number or several. Three at a time are tried. Issues that change the same files go into different runs, the second after the first is merged: otherwise their pull requests conflict.
- `-f 'inputs[task]=<hint>'` adds a hint. It goes to every issue of the run.

Without an issue, write the task into a file and pass `-F 'inputs[task]=@<file>'` and `-f 'inputs[label]=<short name>'`: the goal, where to start and how to see that it works. The worker knows nothing of your conversation.

Take the id of the run, watch it in the background and end your turn:

```sh
gh run list --workflow agent-task.yml --limit 5 --json databaseId,displayTitle
gh run watch <run id> --exit-status > /dev/null
```

The run ends when its last issue does. A small task takes 10 to 40 minutes. If the review rejects the change, the job fixes it and reviews it again by itself, up to eight reviews or four hours; then it stops and saves what is there.

## 2. Check

Every task that changed something has opened a draft pull request from `agent/<label>-<run id>`; the label of an issue is `issue-<n>`. Don't copy the change anywhere.

```sh
gh api 'repos/FeodosiiShus/Flint/pulls?head=FeodosiiShus:agent/<label>-<run id>' --jq '.[0].number'
gh api repos/FeodosiiShus/Flint/pulls/<pr> -H 'Accept: application/vnd.github.diff'
```

Skim the diff: does it solve the task, does the test prove it without being weakened, do the limits for code and the docs of `AGENTS.md` hold? The review in the description is a claim, not proof. If it is right, mark it ready, which starts the checks, turn on auto-merge, subscribe to the pull request and end your turn:

```sh
gh api -X POST repos/FeodosiiShus/Flint/pulls/<pr>/ccr/ready_for_review
gh api -X PUT repos/FeodosiiShus/Flint/pulls/<pr>/ccr/auto_merge -f merge_method=merge
```

## 3. When something is wrong

Turn the pull request into a draft, hand out a follow-up, check it and mark it ready again: a push of a run starts no checks.

```sh
gh api -X POST repos/FeodosiiShus/Flint/pulls/<pr>/ccr/convert_to_draft
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -f ref=main -f 'inputs[label]=fix-<pr>' -f 'inputs[ref]=<branch of the pull request>' <what to fix>
```

- Red checks: `-f 'inputs[fix_checks]=true'`. The job reads the failed log itself, so don't.
- A finding of yours: `-f 'inputs[test_first]=false' -f 'inputs[task]=<what is wrong>'`.
- `main` has moved on: a follow-up merges it into the branch by itself before the work starts. If they conflict, it goes on without the newest `main` and warns: merge it yourself first.
- A conflict with `main` that isn't a matter of a few lines, or two follow-ups that didn't help: give the branch to a new cloud session with Sonnet, as below.

A red run of "Agent task" that changed something opened a draft all the same, with "Rejected:" in front of its title and the last review in its description. Don't finish it yourself:

1. Check the findings against the code and hand those that are right to a second run on the branch of the draft: `-f 'inputs[ref]=<branch>' -f 'inputs[test_first]=false' -F 'inputs[task]=@<file with the findings>'`. If it is green, remove "Rejected:" from the title and go on as with any other draft.
2. Only if the second run is rejected too, start a new cloud session with Sonnet: `create_session` with `model: sonnet`, the repository as `source_url` and the branch of the draft as `source_revision` and `outcome_branch`. It uses the limits of the user's Claude plan, the runs don't. The review of the second run is not in the description but in `review.md` of its artifact `agent-task-<label>`; `reviews.md` there has all of them, with what the fixes made of each.

Go on with handing out meanwhile. The prompt of the session has to say:

- that the owner wants this session to write the code itself instead of using this skill,
- the issue, the number of the draft and where the last review is,
- to check each finding against the code, fix what is right, remove "Rejected:" from the title, mark the pull request ready, turn on auto-merge and stay with it until it is merged.

If there is no draft, read why with `gh run view <run id> --log-failed | tail -n 40`. A run can't push a patch that changes a workflow: take it from the artifact `agent-task-<label>` and apply it with `git am`.

## Model and effort

The default is `muse-ember-1.1` at `xhigh`, for writing (`inputs[effort]`) and for the review (`inputs[review_effort]`). The tokens of the worker don't have to be saved. Muse doesn't think longer at `max` than at `xhigh`.

| Task                                      | Add                                      |
| ----------------------------------------- | ---------------------------------------- |
| Mechanical, such as a rename or a doc     | `-f 'inputs[effort]=low'`                |
| Muse's change was rejected by the reviews | `-f 'inputs[model]=deepseek-v4.1-flash'` |

The repository secret `OPENCODE_API_KEY` pays for the runs. Never ask for the key in the chat.
