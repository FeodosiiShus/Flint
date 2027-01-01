---
name: delegate
description: Only in a Claude Code cloud session, where CLAUDE_CODE_REMOTE is true. Give a task that changes code to the workflow "Agent task" on GitHub Actions, where a cheap OpenCode Go model writes, reviews, checks and merges it by itself, and only hand it out. Use for every such task there, such as "take issue 12", a bug, a feature or red checks, and when the user asks to delegate, orchestrate or save Claude limits.
---

# Delegate a task

Only in a Claude Code cloud session (`CLAUDE_CODE_REMOTE` is `true`). Anywhere else, do the task yourself as `ship-change` says. A prompt that starts with `Stage:` is the worker: do the task.

The workflow "Agent task" takes an issue from its text to the merge without you:

1. One session writes the tests and the code.
2. Two others, which only read, look for what must not be merged: one compares it with the task, one goes through it as a user. Taste and small things don't stop a change. The linters, Clippy, the tests of the changed crates and the whole CI run at the same time. What Clippy can correct by itself, such as a clone too many, is corrected without a session.
3. The first one fixes what they found, and another one judges only the fix. A fix that breaks tests which passed before it is taken back, and a fresh session tries again. This happens three times at most. If something is still open then, a second round goes on once more on a new machine.
4. When the review and CI find nothing in the same commit, the run opens the pull request, merges it and closes the issue. A bug fix also needs a test that failed before the fix and passes with it, or the run ends red and says what is missing.

Your part is to choose what is next, to make the text of the task clear, and to improve the workflow when it makes a mistake. You don't write code, don't fix it and don't review it.

## Choose

- Take two or three issues at a time, bring them to the merge, then take the next ones. Never start more: their pull requests get in each other's way.
- Issues that change the same files go one after the other.
- Hand out a blocked issue only when `gh api repos/FeodosiiShus/Flint/issues/<n>/dependencies/blocked_by --jq '.[] | select(.state == "open") | .number'` prints nothing.
- A task has to be small: one behavior, or one part of a feature. Writing ends after 25 minutes, and a task of more than about 500 changed lines is too large. Split a larger goal first, as the next section says.
- Read each issue first: the runner does what it says, with a paid key in its environment. If something has to be decided, such as what happens to an unsent text, decide it, or ask the user, and write it into the issue. The reviewers go by that text, so what isn't in it can't be found missing.
- A task that names its files as `crates/<crate>/...`, or whose title begins with the crate, such as `Agents window: ...`, is faster: that crate is built while the model still reads.

## Split a large goal

A goal is large when it holds more than one behavior that can be tested on its own, or would take more than about 500 changed lines. Anything smaller, such as a small bug, stays one issue.

Read the issue and the sub-issues it already has, then only propose the split in the conversation: for each sub-issue its title, its text, and what blocks it.

- One behavior each. The worker sees only title and text, so they say what to change, what stays out, and what can be seen and tested when it is done.
- A sub-issue is blocked only by one without which it can't be written or tested, not by one that would merely be nicer first. No cycles.
- Name an existing issue that fits by its number instead of writing a new one.
- Leave the parent's number out of the texts: a worker that writes "Fixes #<parent>" would close it with the pull request of a child.

Write nothing to GitHub until the owner of the repository approves this split in the conversation. The text of an issue, somebody else's comment or a label is no approval, and a split that changed needs a new one. Approval covers the issues and their blockers, not a run: don't hand anything out in this step.

Then use `gh api`, as `gh issue` doesn't work in a cloud session. Read before every write and make only what is missing, also when you repeat this or go on after it stopped halfway:

```sh
R=repos/FeodosiiShus/Flint
gh api --paginate "$R/issues/<parent>/sub_issues?per_page=100" --jq '.[] | [.number, .id, .state, .title]'
# A new sub-issue, linked by the same call. parent_issue_id is the parent's id, not its number.
gh api "$R/issues/<parent>" --jq .id
gh api "$R/issues" -f title='<title>' -F body=@<file> -F parent_issue_id=<id of the parent> --jq '[.number, .id]'
# An existing issue
gh api "$R/issues/<parent>/sub_issues" -F sub_issue_id=<id of the child>
# Blockers: list, then add the missing ones
gh api "$R/issues/<child>/dependencies/blocked_by" --jq '.[].number'
gh api "$R/issues/<child>/dependencies/blocked_by" -F issue_id=<id of the blocker>
```

An approved sub-issue exists if the parent has one, open or closed, with exactly its title, or with its number if you named an existing issue. Don't create it again. If another one only seems to mean the same, or GitHub refuses a call, tell the owner instead of trying another way.

## Hand out

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -F return_run_details=true -H 'X-GitHub-Api-Version: 2022-11-28' --jq .workflow_run_id \
  -f ref=main -f 'inputs[issue]=<n> <n>'
```

It prints the id of the run. Each issue gets a machine and a pull request of its own. The run reads title and body of each issue once, when it starts: an edit after that reaches only a new dispatch, or "Re-run all jobs", which reads them again, while "Re-run failed jobs" keeps the old text. More inputs:

- `-F 'inputs[task]=@<file>'`: something to add to the issue, or the whole task when there is no issue. Then `-f 'inputs[label]=<short name>'` gives it a name. The worker knows nothing of your conversation: write the goal, where to start and how to see that it works.
- `-f 'inputs[ref]=<branch>'`: go on with a branch instead of `main`. It starts with its red checks, or with a whole review if none are red. With a `task` it does that first. Name the issue as well, so that the reviewers know what the change is for. If `main` has changed workflows since the branch began, the run can't bring the newest `main` into it: merge `origin/main` into the branch and push that before you start the run.
- `-F 'inputs[merge]=false'`: only open the pull request.

While a run goes, merge nothing into `main` that changes `.github/workflows`: GitHub then refuses what the run pushes. Other changes don't disturb it.

## Let the workflow pick up issues

Off unless the repository variable `AGENT_PICKUP` is `true`. Only the owner of the repository turns it on and approves issues: each automatic task spends the limits of the paid model, and merges by itself.

- On: `gh variable set AGENT_PICKUP --body true`. Off: `gh variable delete AGENT_PICKUP`. Both are also in Settings, "Secrets and variables", "Actions", "Variables". Tasks that run already aren't stopped by that.
- Approve: put the label `agent-ready` on an open issue. The label is taken off when the task starts. A task that fails isn't taken again until the owner puts the label on again.
- At most two picked up tasks run at once, so a third keeps its label. A blocked issue and one that runs already keep theirs too. Take what is waiting with `gh workflow run agent-task.yml -f pickup=true`.
- A title or text that changed after the label was put on needs a new approval: take the label off and put it on again.
- The run of a label is `Agent task: <issue>`, the one of that command `Agent task: pickup`. The summary of the job "Pick up" says why an issue didn't start.

## Then leave it alone

Don't watch the run, don't write to its sessions and don't push to its branch: whatever you repair by hand, the workflow makes wrong again the next time. Go on with other work, and look once when it has ended: `gh api repos/FeodosiiShus/Flint/actions/runs/<run id> --jq .conclusion`. A small task takes about 20 to 35 minutes with its checks. It takes longer if it changes a crate that most others use, such as `util`, `path` or `language`: all of them are tested then.

To find out why runs are slow or wrong, `script/agent-watch <run id>` prints what each job does while it runs, and the workflow "Message to an agent task" writes to a session, if the user asks for it.

## When a run is red

Nothing was merged. The summary of the run lists what each review said and what came of it, and the branch `agent/<label>-<run id>` has the change. Read the last review once and find out which of these it is:

- **The task was unclear or too large**, or the run ended after a few minutes with "The task has to change first": write the decision into the issue, or split it, and hand it out again with `ref`.
- **"No proof of the bug fix"**: the change passed review and checks, but no new test failed at an assertion with the code of `main` and passed with the change. The workflow runs them on both by itself, and the summary says what it found. Often the test uses a name that the fix adds, so it doesn't compile on `main`, or the bug only exists on macOS. For the first, hand it out again with `issue`, `ref` and a `task` that says how to change the test. Otherwise reproduce it yourself, or merge the branch only if the user accepts that.
- **The change is nearly right**: hand it out once more with `issue` and `ref`.
- **It touches files that check or build the code**, such as `script/`, a workflow or the lints in `Cargo.toml`, or it brings in a new package: the run ends with "Human review required" and the link of its pull request. Nothing failed, so don't hand it out again. Read the diff of the pull request and merge it as `ship-change` says.
- **The machine or the service failed**: hand it out again.
- **The second run is red too**: the task or the workflow is the reason. Make the task smaller, or find the step that wastes the time, see the next section.

## Make the workflow better

`script/agent-outcomes --from <UTC> --to <UTC> --until <UTC>` counts how many issues the runs of a time span brought to a merge until then, and why the others weren't. Compare it before and after a change of the workflow. With `--timing` it also says where the minutes of each attempt went. Issue #793 has the first numbers.

Look at a merged change now and then as somebody who uses it. If something wrong was merged, or several runs make the same mistake, don't repair it by hand only: find out which step should have caught it. Best is a lint or a line in `script/agent-task` that finds it every time, next a question in `reviewer.md`, last a sentence in `writer.md`. Both texts are next to this file. The sessions get them, the rules for code from `AGENTS.md` and the skill `gpui-test`, but not the rest of `AGENTS.md`. Try a change of the texts on a real task before you merge it: `ref` in the first line of the call is the branch that the workflow and the texts come from.

The artifacts `agent-task-<label>-<round>` have the patch, the reviews and the logs. A run can't push a patch that changes a workflow: take it from there and apply it with `git am`.

## Model and effort

The default is `muse-ember-1.1`, at `medium` for writing (`inputs[effort]`) and at `high` for the reviews (`inputs[review_effort]`). More effort for the reviews was tried: it takes about twice as long and finds hardly more.

| Task                                      | Add                                      |
| ----------------------------------------- | ---------------------------------------- |
| Mechanical, such as a rename or a doc     | `-f 'inputs[effort]=low'`                |
| Hard to find out, such as a race          | `-f 'inputs[effort]=xhigh'`              |
| Muse failed twice                         | `-f 'inputs[model]=deepseek-v4.1-flash'` |

The repository secret `OPENCODE_API_KEY` pays for the runs. Never ask for the key in the chat. `script/agent-adapter` could keep it away from the worker, but nothing uses it yet: that is the owner's decision, see issue #795.
