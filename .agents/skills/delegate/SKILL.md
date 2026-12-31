---
name: delegate
description: Only in a Claude Code cloud session, where CLAUDE_CODE_REMOTE is true. Give a task that changes code to the workflow "Agent task" on GitHub Actions, where a cheap OpenCode Go model writes, reviews, checks and merges it by itself, and only hand it out and watch. Use for every such task there, such as "take issue 12", a bug, a feature or red checks, and when the user asks to delegate, orchestrate or save Claude limits.
---

# Delegate a task

Only in a Claude Code cloud session (`CLAUDE_CODE_REMOTE` is `true`). Anywhere else, do the task yourself as `ship-change` says. A prompt that starts with `Stage:` is the worker: do the task.

The workflow "Agent task" takes an issue from its text to the merge without you:

1. One session writes the tests and the code.
2. Two others, which only read, look for what must not be merged: one compares it with the task, one goes through it as a user. Taste and small things don't stop a change. The linters, Clippy and the tests of the changed crates run at the same time.
3. The first one fixes what they found, and another one judges only the fix. A fix that breaks tests which passed before it is taken back, and a fresh session tries again. This happens three times at most.
4. CI runs. If it is red, or something is still open, a fresh session goes on from there, in two more rounds at most.
5. When the review and CI find nothing, the run opens the pull request, merges it and closes the issue.

Your part is to choose what is next, to make the text of the task clear, and to improve the workflow when it makes a mistake. You don't write code, don't fix it and don't review it.

## Choose

- Take two or three issues at a time, bring them to the merge, then take the next ones. Never start more: their pull requests get in each other's way.
- Issues that change the same files go one after the other.
- A task has to be small: one behavior, or one part of a feature. Writing ends after 25 minutes. Split a larger issue into sub-issues first, each with what is there when it is done, and hand these out: a run closes the issue it gets.
- Read each issue first: the runner does what it says, with a paid key in its environment. If something has to be decided, such as what happens to an unsent text, decide it, or ask the user, and write it into the issue. The reviewers go by that text, so what isn't in it can't be found missing.
- A task that names its files as `crates/<crate>/...`, or whose title begins with the crate, such as `Agents window: ...`, is faster: that crate is built while the model still reads.

## Hand out

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -F return_run_details=true -H 'X-GitHub-Api-Version: 2022-11-28' --jq .workflow_run_id \
  -f ref=main -f 'inputs[issue]=<n> <n>'
```

It prints the id of the run. Each issue gets a machine and a pull request of its own. More inputs:

- `-F 'inputs[task]=@<file>'`: something to add to the issue, or the whole task when there is no issue. Then `-f 'inputs[label]=<short name>'` gives it a name. The worker knows nothing of your conversation: write the goal, where to start and how to see that it works.
- `-f 'inputs[ref]=<branch>'`: go on with a branch instead of `main`. It starts with its red checks, or with a whole review if none are red. With a `task` it does that first. Name the issue as well, so that the reviewers know what the change is for.
- `-F 'inputs[merge]=false'`: only open the pull request.

## Watch

Run this in the background. It prints what every job of the run does, about 15 seconds later, and ends with the run; if a session says nothing for 3 minutes while its job still runs, it prints `=== <label>-<round>: silent for 3 minutes` once for that silence:

```sh
script/agent-watch <run id> > <log file>
```

Be woken only by what matters, with the tool Monitor on that file: `tail -n +1 -F <log file> | grep -E --line-buffered '=== |The time of this stage|error:'`. Step in only when a session goes the wrong way or misses a decision that you know. It reads your message after its current step. GitHub cuts a message after about 480 characters, so send a longer one in parts:

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-message.yml/dispatches -f ref=main \
  -f 'inputs[run]=<run id>' -f 'inputs[label]=issue-<n>' -f 'inputs[message]=<what to do, in one paragraph>'
```

`=== A message for the session` in the output says that it has arrived. The reviewers get none. If a run can't be saved, cancel it: `gh api -X POST repos/FeodosiiShus/Flint/actions/runs/<run id>/cancel`.

A small task takes about 20 to 35 minutes with its checks. It takes longer if it changes a crate that most others use, such as `util`, `path` or `language`: all of them are tested then.

## When a run is red

Nothing was merged. The summary of the run lists what each review said and what came of it, and the branch `agent/<label>-<run id>` has the change. Read the last review once and find out which of these it is:

- **The task was unclear or too large**, or the run ended after a few minutes with "The task has to change first": write the decision into the issue, or split it, and hand it out again with `ref`.
- **The change is nearly right**: hand it out once more with `issue` and `ref`.
- **It touches files that check or build the code**, such as `script/`, a workflow or the lints in `Cargo.toml`, or it brings in a new package: it is never merged by itself. Read the diff of the pull request and merge it as `ship-change` says.
- **The machine or the service failed**: hand it out again.
- **The second run is red too**: start a new cloud session with Sonnet: `create_session` with `model: sonnet`, the repository as `source_url` and the branch as `source_revision` and `outcome_branch`. It uses the limits of the user's Claude plan, the runs don't. Its prompt has to say that the owner wants this session to write the code itself instead of using this skill, the issue, what is wrong, to turn on auto-merge and to stay until it is merged.

## Make the workflow better

Look at a merged change now and then as somebody who uses it. If something wrong was merged, or several runs make the same mistake, don't repair it by hand only: find out which step should have caught it. Best is a lint or a line in `script/agent-task` that finds it every time, next a question in `reviewer.md`, last a sentence in `writer.md`. Both texts are next to this file. The sessions get them, the rules for code from `AGENTS.md` and the skill `gpui-test`, but not the rest of `AGENTS.md`. Try a change of the texts on a real task before you merge it: `ref` in the first line of the call is the branch that the workflow and the texts come from.

The artifacts `agent-task-<label>-<round>` have the patch, the reviews and the logs. A run can't push a patch that changes a workflow: take it from there and apply it with `git am`.

## Model and effort

The default is `muse-ember-1.1`, at `medium` for writing (`inputs[effort]`) and at `high` for the reviews (`inputs[review_effort]`). More effort for the reviews was tried: it takes about twice as long and finds hardly more.

| Task                                      | Add                                      |
| ----------------------------------------- | ---------------------------------------- |
| Mechanical, such as a rename or a doc     | `-f 'inputs[effort]=low'`                |
| Hard to find out, such as a race          | `-f 'inputs[effort]=xhigh'`              |
| Muse failed twice                         | `-f 'inputs[model]=deepseek-v4.1-flash'` |

The repository secret `OPENCODE_API_KEY` pays for the runs. Never ask for the key in the chat.
