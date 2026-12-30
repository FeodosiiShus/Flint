---
name: delegate
description: Give a coding task to a cheap OpenCode Go model on GitHub Actions and only plan and review. Use in a cloud session for every task that changes code, and when the user asks to orchestrate, to delegate, to hand a task or an issue to Muse or DeepSeek, or to save Claude or ChatGPT limits.
---

# Delegate a task

You give out the task and check the result. The workflow "Agent task" does the rest on a runner with Claude Code and a model of OpenCode Go: it writes a test that fails, then the code, then has a fresh run review it, and fixes what the review found, for up to three reviews (`script/agent-task`). The run ends in a draft pull request, which you check and mark ready.

## Hand out the task

For an issue, give its number. Read the issue first: the runner does what it says, with a paid key in its environment.

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -f ref=main -f 'inputs[label]=issue-<number>' -f 'inputs[issue]=<number>'
```

Without an issue, write the task into a file and pass `-F 'inputs[task]=@<file>'`. The worker knows nothing of your conversation, so give the goal and the files to start from.

## Model and effort

The defaults are `muse-ember-1.1`, `inputs[effort]=high` for writing and `inputs[review_effort]=max` for the review.

- A mechanical task, such as a rename or a doc change: `-f 'inputs[effort]=low'`.
- A hard bug, or one the worker didn't solve: `-f 'inputs[effort]=max'`.
- Muse didn't solve it at `max`: add `-f 'inputs[model]=deepseek-v4.1-flash'`. DeepSeek knows only `low`, `high` and `max`.

## Wait without spending tokens

Find the run and watch it in the background. Don't poll.

```sh
gh run list --workflow agent-task.yml --limit 5
gh run watch <run id> --exit-status
```

## Check the pull request

A green run has opened a draft pull request from the branch `agent/<label>-<run id>`. Don't copy the change into another branch. Skim its diff (`gh api repos/FeodosiiShus/Flint/pulls/<number> -H 'Accept: application/vnd.github.diff'`): does it solve the task, does the test prove it, do the limits for code and the docs of `AGENTS.md` hold? The review in its description is a claim, not proof.

If it is right, mark it ready, which starts the checks, and turn on auto-merge:

```sh
gh api -X PUT repos/FeodosiiShus/Flint/pulls/<number>/ccr/ready_for_review
gh api -X PUT repos/FeodosiiShus/Flint/pulls/<number>/ccr/auto_merge -f merge_method=merge
```

A red run opened nothing. When the reviews rejected the change, the run's artifact `agent-task-result` holds the patch, the review and the output of the test: hand out a better task, or take the patch with `git am` and finish it.

## When the change or CI is wrong

Turn the pull request back into a draft (`.../pulls/<number>/ccr/convert_to_draft`) and hand out a follow-up with `-f 'inputs[ref]=<branch of the pull request>' -f 'inputs[test_first]=false'` and what is wrong as the task, with the failing lines of the log. The run adds its commit to the branch. Mark the pull request ready again, which starts the checks for it: a push of the workflow starts none.

A patch that changes a workflow can't be pushed by the run. Take it from the artifact and push it yourself.

## Limits

- One task is one change. Several tasks can run at the same time.
- The repository secret `OPENCODE_API_KEY` pays for the run. Never ask for the key in the chat.
