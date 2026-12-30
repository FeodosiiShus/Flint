---
name: delegate
description: Give a coding task to a cheap OpenCode model on GitHub Actions and only plan and review. Use when the user asks to orchestrate, to delegate, to hand a task to Muse or DeepSeek, or to save Claude or ChatGPT limits.
---

# Delegate a task

You plan and review. The workflow "Agent task" runs OpenCode on a runner, and its result is a patch. Shipping stays with you: the `ship-change` skill applies.

## Hand out the task

The worker knows nothing of your conversation. Write the task into a file: the goal, the report or the failing log lines, the files to start from and the test that has to pass. Then:

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -f ref=main -f 'inputs[label]=<short-name>' -f 'inputs[ref]=<branch to start from>' \
  -F 'inputs[task]=@<file>'
```

The model is `opencode-go/muse-ember-1.1`. For a task it didn't solve, add `-f 'inputs[model]=opencode-go/deepseek-v4.1-flash'`.

## Wait without spending tokens

Find the run and watch it in the background. Don't poll.

```sh
gh run list --workflow agent-task.yml --limit 5
gh run watch <run id> --exit-status
```

## Take the result

```sh
folder="$(mktemp -d)"
id="$(gh api repos/FeodosiiShus/Flint/actions/runs/<run id>/artifacts --jq '.artifacts[0].id')"
gh api "repos/FeodosiiShus/Flint/actions/artifacts/$id/zip" > "$folder/patch.zip"
unzip -q "$folder/patch.zip" -d "$folder"
git apply --3way --index "$folder/agent-task.patch"
```

The worker's report is at the end of the job log: `gh api repos/FeodosiiShus/Flint/actions/jobs/<job id>/logs`. It is a claim, not a proof. Read the diff before you commit, and check the test, the limits for code and the docs from `AGENTS.md` yourself.

## When CI fails

Hand out a new task with the pull request's branch as `inputs[ref]` and the failing lines of the log in the task.

## Limits

- One task is one change. Several tasks can run at the same time.
- The repository secret `OPENCODE_API_KEY` pays for the run. Never ask for the key in the chat.
