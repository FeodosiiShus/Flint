---
name: delegate
description: Only in a Claude Code cloud session, where CLAUDE_CODE_REMOTE is true. Give a task that changes code to the workflow "Agent task" on GitHub Actions, where a cheap OpenCode Go model writes, reviews, checks and merges it by itself, and only hand it out. Use for every such task there, such as "take issue 12", a bug, a feature or red checks, and when the user asks to delegate, orchestrate or save Claude limits.
---

# Delegate a task

Only in a Claude Code cloud session (`CLAUDE_CODE_REMOTE` is `true`). Anywhere else, do the task yourself as `ship-change` says. A prompt that starts with `Stage:` is the worker: do the task.

The workflow "Agent task" takes an issue from its text to the merge without you:

1. One session writes the tests and the code.
2. Two others, which only read, look for what must not be merged: one compares it with the task, one goes through it as a user. Taste and small things don't stop a change. The linters, Clippy, the tests of the changed crates and the whole CI run at the same time.
3. The first one fixes what they found, and another one judges only the fix. A fix that breaks tests which passed before it is taken back, and a fresh session tries again. This happens three times at most. If something is still open then, a second round goes on once more on a new machine.
4. When the review and CI find nothing in the same commit, the run opens the pull request, merges it and closes the issue. A bug fix also needs a test that failed before the fix and passes with it, or the run ends red and says what is missing.

Your part is to choose what is next, to make the text of the task clear, and to improve the workflow when it makes a mistake. You don't write code, don't fix it and don't review it.

## Choose

- Take two or three issues at a time, bring them to the merge, then take the next ones. Never start more: their pull requests get in each other's way.
- Issues that change the same files go one after the other.
- A task has to be small: one behavior, or one part of a feature. Writing ends after 25 minutes, and a task of more than about 500 changed lines is too large. Split a larger issue into sub-issues first, each with what is there when it is done, and hand these out: a run closes the issue it gets.
- Read each issue first: the runner does what it says, with a paid key in its environment. If something has to be decided, such as what happens to an unsent text, decide it, or ask the user, and write it into the issue. The reviewers go by that text, so what isn't in it can't be found missing.
- A task that names its files as `crates/<crate>/...`, or whose title begins with the crate, such as `Agents window: ...`, is faster: that crate is built while the model still reads.

## Hand out

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -F return_run_details=true -H 'X-GitHub-Api-Version: 2022-11-28' --jq .workflow_run_id \
  -f ref=main -f 'inputs[issue]=<n> <n>'
```

It prints the id of the run. Each issue gets a machine and a pull request of its own. The run reads title and body of each issue once, when it starts: an edit after that reaches only a new dispatch, or "Re-run all jobs", which reads them again, while "Re-run failed jobs" keeps the old text. More inputs:

- `-F 'inputs[task]=@<file>'`: something to add to the issue, or the whole task when there is no issue. Then `-f 'inputs[label]=<short name>'` gives it a name. The worker knows nothing of your conversation: write the goal, where to start and how to see that it works.
- `-f 'inputs[ref]=<branch>'`: go on with a branch instead of `main`. It starts with its red checks, or with a whole review if none are red. With a `task` it does that first. Name the issue as well, so that the reviewers know what the change is for.
- `-F 'inputs[merge]=false'`: only open the pull request.

## Then leave it alone

Don't watch the run, don't write to its sessions and don't push to its branch: whatever you repair by hand, the workflow makes wrong again the next time. Go on with other work, and look once when it has ended: `gh api repos/FeodosiiShus/Flint/actions/runs/<run id> --jq .conclusion`. A small task takes about 20 to 35 minutes with its checks. It takes longer if it changes a crate that most others use, such as `util`, `path` or `language`: all of them are tested then.

To find out why runs are slow or wrong, `script/agent-watch <run id>` prints what each job does while it runs, and the workflow "Message to an agent task" writes to a session, if the user asks for it.

## When a run is red

Nothing was merged. The summary of the run lists what each review said and what came of it, and the branch `agent/<label>-<run id>` has the change. Read the last review once and find out which of these it is:

- **The task was unclear or too large**, or the run ended after a few minutes with "The task has to change first": write the decision into the issue, or split it, and hand it out again with `ref`.
- **"No proof of the bug fix"**: the change passed review and checks, but no test is shown to have reproduced the bug. The summary says why. Reproduce it yourself, or merge the branch only if the user accepts that.
- **The change is nearly right**: hand it out once more with `issue` and `ref`.
- **It touches files that check or build the code**, such as `script/`, a workflow or the lints in `Cargo.toml`, or it brings in a new package: it is never merged by itself. Read the diff of the pull request and merge it as `ship-change` says.
- **The machine or the service failed**: hand it out again.
- **The second run is red too**: the task or the workflow is the reason. Make the task smaller, or find the step that wastes the time, see the next section.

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
