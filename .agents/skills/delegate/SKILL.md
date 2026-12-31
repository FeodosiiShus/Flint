---
name: delegate
description: Only in a Claude Code cloud session, where CLAUDE_CODE_REMOTE is true. Run a task that changes code on GitHub Actions with a cheap OpenCode Go model, and only hand it out and check the result. Use for every such task there, such as "take issue 12", a bug, a feature or red checks, and when the user asks to delegate, orchestrate or save Claude limits.
---

# Delegate a task

Only in a Claude Code cloud session (`CLAUDE_CODE_REMOTE` is `true`). Anywhere else, do the task yourself as `ship-change` says. A prompt that starts with `Stage:` is the worker: do the task.

The workflow "Agent task" does the work: one session writes the tests and the code and runs only these tests. A fresh one reviews once, while Clippy and our own lints check the code, and the first one fixes what they found. Then the job opens the pull request, starts "Checks", and if they are red, fixes them by their log, twice at most. It starts with the fix as soon as a linter is red and doesn't wait for the tests. Your part is to hand out, to read the diff and to turn on auto-merge.

## Spend little

- For an issue, don't explore the code: its number is the task.
- Don't wait in the foreground, and don't read the whole log: look at the live output when it is time to step in.
- Don't write or fix code yourself, except in the cases that `AGENTS.md` names.
- Hand out several issues in one run: each gets a machine and a pull request of its own.

## Hand out

Read the issues first: the runner does what they say, with a paid key in its environment.

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -f ref=main -f 'inputs[issue]=<n> <n> <n>'
```

- One number or several. Three at a time are tried. Issues that change the same files go into different runs, the second after the first is merged: otherwise their pull requests conflict.
- A task that names its files as `crates/<crate>/...`, or whose title begins with the crate, such as `Agents window: ...`, is faster: that crate is built while the model still reads.
- `-f 'inputs[task]=<hint>'` adds a hint. It goes to every issue of the run.

Without an issue, write the task into a file and pass `-F 'inputs[task]=@<file>'` and `-f 'inputs[label]=<short name>'`: the goal, where to start and how to see that it works. The worker knows nothing of your conversation.

To get the id of the run, add `-F return_run_details=true -H 'X-GitHub-Api-Version: 2022-11-28' --jq .workflow_run_id`.

## Watch and step in

Run this in the background. It prints what every job of the run does, about 15 seconds later, and ends with the run; if a session says nothing for 3 minutes while its job still runs, it prints `=== <label>-<round>: silent for 3 minutes` once for that silence:

```sh
script/agent-watch <run id> > <log file>
```

Be woken only by what matters, with the tool Monitor on that file: `tail -n +1 -F <log file> | grep -E --line-buffered '=== |Exit code|The time of this stage|error:'`. Step in when a session goes the wrong way, repeats itself, or misses something that you know. It reads your message after its current step. GitHub cuts a message after about 480 characters, so send a longer one in parts:

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-message.yml/dispatches -f ref=main \
  -f 'inputs[run]=<run id>' -f 'inputs[label]=issue-<n>' -f 'inputs[message]=<what to do, in one paragraph>'
```

`=== A message for the session` in the output says that it has arrived. The reviewer gets none: a message sent during the review reaches the fix after it, if there is one. If a run can't be saved, cancel it instead of letting it end: `gh api -X POST repos/FeodosiiShus/Flint/actions/runs/<run id>/cancel`.

The run ends when its last issue does. A small task takes about 20 minutes with its checks, and 30 if it changes a crate that most others use, such as `util`, `path` or `language`: all of them are tested then. The limits are 25 minutes for writing, 10 for the review and 20 for a fix, so a task has to be small: give one behavior or one part of a feature to a run. What isn't finished when the time of a stage is over goes on to the next stage as it is.

## Check

A green run has left a draft pull request with green checks, from `agent/<label>-<run id>`; the label of an issue is `issue-<n>`. Don't copy the change anywhere.

```sh
gh api 'repos/FeodosiiShus/Flint/pulls?head=FeodosiiShus:agent/<label>-<run id>' --jq '.[0].number'
gh api repos/FeodosiiShus/Flint/pulls/<pr> -H 'Accept: application/vnd.github.diff'
```

Read the diff: does it solve the task, does the test prove it without being weakened, does nothing get around a check, do the limits for code and the docs of `AGENTS.md` hold? Nobody reviewed the fixes that came after the review, and the review in the description is a claim, not proof. If it is right, mark it ready, turn on auto-merge and end your turn. The job opens it as a draft because GitHub doesn't merge a pull request of a workflow until a person has started its checks. They skip what passed in the job:

```sh
gh api -X POST repos/FeodosiiShus/Flint/pulls/<pr>/ccr/ready_for_review
gh api -X PUT repos/FeodosiiShus/Flint/pulls/<pr>/ccr/auto_merge -f merge_method=merge
```

GitHub answers that the pull request is in a clean state when nothing is left to wait for: then merge it as `ship-change` says.

## When something is wrong

Hand out a follow-up on the same branch. It merges `main` into it, and starts the checks again by itself:

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -f ref=main -f 'inputs[label]=fix-<pr>' -f 'inputs[ref]=<branch of the pull request>' <what to fix>
```

- A finding of yours: `-F 'inputs[task]=@<file with the findings>'`.
- Red checks of a pull request that the job didn't see, such as after a push of yours: `-f 'inputs[fix_checks]=true'`. The job reads the failed log itself, so don't.
- A conflict with `main`: merge it yourself first if it is a matter of a few lines. The job goes on without the newest `main` and warns.

A red run means that the checks are still red after two fixes, or that a stage failed. Look at the end of the failed log once: is it this change, or `main`, or the machine?

1. Give it a second run on the branch, with what you know about the cause.
2. Only if that is red too, start a new cloud session with Sonnet: `create_session` with `model: sonnet`, the repository as `source_url` and the branch as `source_revision` and `outcome_branch`. It uses the limits of the user's Claude plan, the runs don't. Its prompt has to say that the owner wants this session to write the code itself instead of using this skill, the issue, the number of the pull request, what is wrong, to turn on auto-merge and to stay until it is merged.

What the worker is told stands in `writer.md` and `reviewer.md` next to this file. It gets these, the rules for code from `AGENTS.md` and the skill `gpui-test`, but not the rest of `AGENTS.md`. If several runs make the same mistake, change the text there, or better forbid it in `script/agent-task`.

Go on with handing out meanwhile. The artifacts `agent-task-<label>-<round>` have the patch, the review, what came of it and the logs. A run can't push a patch that changes a workflow: take it from there and apply it with `git am`.

## Model and effort

The default is `muse-ember-1.1`, at `medium` for writing (`inputs[effort]`) and at `high` for the review (`inputs[review_effort]`).

| Task                                      | Add                                      |
| ----------------------------------------- | ---------------------------------------- |
| Mechanical, such as a rename or a doc     | `-f 'inputs[effort]=low'`                |
| Hard to find out, such as a race          | `-f 'inputs[effort]=xhigh'`              |
| Muse failed twice                         | `-f 'inputs[model]=deepseek-v4.1-flash'` |

The repository secret `OPENCODE_API_KEY` pays for the runs. Never ask for the key in the chat.
