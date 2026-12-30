---
name: delegate
description: Give a coding task to a cheap OpenCode Go model on GitHub Actions and only plan and review. Use in a cloud session for every task that changes code, and when the user asks to orchestrate, to delegate, to hand a task or an issue to Muse or DeepSeek, or to save Claude or ChatGPT limits.
---

# Delegate a task

You give out the task and check the result. The workflow "Agent task" does the rest on a runner with Claude Code and a model of OpenCode Go: it writes a test that fails, then the code, then has a fresh run review it, and fixes what the review found, for up to three reviews (`script/agent-task`). Shipping stays with you: the `ship-change` skill applies.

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

A red run can still hold a change that the reviews rejected.

## Take the result

```sh
folder="$(mktemp -d)"
id="$(gh api repos/FeodosiiShus/Flint/actions/runs/<run id>/artifacts --jq '.artifacts[0].id')"
gh api "repos/FeodosiiShus/Flint/actions/artifacts/$id/zip" > "$folder/result.zip"
unzip -q "$folder/result.zip" -d "$folder"
git am --3way "$folder/agent-task.patch"
```

The patch has the test as a commit of its own, before the code. `review.md` is the last review and `test.log` the last run of the test. They are claims, not proof: read the diff, and check the test, the limits for code and the docs from `AGENTS.md` yourself. Then push and open the pull request as `ship-change` says.

## When CI fails

Hand out a follow-up with `-f 'inputs[ref]=<branch of the pull request>' -f 'inputs[test_first]=false'` and the failing lines of the log as the task.

## Limits

- One task is one change. Several tasks can run at the same time.
- The repository secret `OPENCODE_API_KEY` pays for the run. Never ask for the key in the chat.
