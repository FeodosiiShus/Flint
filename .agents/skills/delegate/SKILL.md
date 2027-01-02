---
name: delegate
description: Operates Flint's Agent task workflow on GitHub Actions. Use to delegate or orchestrate batches, watch reviews and checks, interpret failures, compare providers, or repair the factory. Follow the repository's delegation rules for deciding which tasks to send.
---

# Run tasks through the factory

The workflow "Agent task", the factory, takes an issue from its text to the merge without you. You choose the tasks, hand them out, watch, judge what came of it, and improve the factory. You don't write, fix or review the change of a run.

## Rules

1. **Never repair a run.** While it works, don't push to its branch, don't write to its session, don't cancel it and don't run one of its jobs again. What you repair by hand, the factory gets wrong again the next time, and a run that somebody helped says nothing about the factory.
2. **A run that goes wrong is a defect of the factory until you know better.** The models are able. When one gives up, repeats itself or is told something late, find the step of the factory that made this easy, and change that step ("Improve the factory"). Only then look at the task, and last at the model.
3. **While runs work, merge nothing into `main` that changes `.github/workflows`.** GitHub then refuses what the runs push. Prepare such a change and merge it between two batches. Other changes don't disturb a run: it keeps the scripts of the commit it started from.
4. **Hand out only what you have read.** A run does what the issue says, with a paid key in its environment, and merges by itself. Never ask for the key in the chat.
5. **At most six tasks at a time**, no two of them in the same crate. A task that the user names goes alone, or with the others they name.

Follow "Who writes the code" in `AGENTS.md` for automatic delegation; otherwise use this skill when the user asks for it. A prompt that starts with `Stage:` is the worker of the factory itself: do the task instead of dispatching another run.

All commands are for the repository `FeodosiiShus/Flint`. They use `gh api`, because `gh issue` and `gh pr` don't work in a cloud session.

## What a run does

1. One session writes the tests and the code.
2. Two others, which only read, look for what must not be merged: one compares it with the task, one goes through it as a user. The linters, Clippy, the tests of the changed crates and the whole CI run at the same time.
3. The first session fixes what they found, and another one judges only the fix. The first round has up to three such fixes, not counting those that only settle what a linter found. If something is still open then, a second round with two fixes goes on once more on a new machine.
4. When the review and CI find nothing in the same commit, the run opens the pull request, merges it and closes the issue. A bug fix also needs a test that failed before the fix and passes with it.

## One batch

### 1. Choose

The queue is the milestones of the repository whose titles begin with `Queue`. Their descriptions give the order.

```sh
gh api repos/FeodosiiShus/Flint/milestones --jq '.[] | [.number, .title, .open_issues, .description]'
gh api 'repos/FeodosiiShus/Flint/issues?milestone=<number>&state=open&per_page=100' --jq '.[] | select(.pull_request | not) | [.number, .title]'
gh api repos/FeodosiiShus/Flint/issues/<n> --jq '.title, .body'
```

- Take from "Queue 1: ready for Agent task". "Queue 0" is the factory itself and "Queue 2" changes workflows or CI: you do those yourself with the skill `ship-change`. "Queue 3" has to be split first, see [split.md](split.md).
- Leave out what is at work already, and what has an open pull request:
  ```sh
  gh api 'repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/runs?per_page=30' --jq '.workflow_runs[] | select(.status != "completed") | .display_title'
  gh api 'repos/FeodosiiShus/Flint/pulls?state=open&per_page=100' --jq '.[] | [.number, .head.ref, .title]'
  ```
- Leave out a blocked issue: one for which `gh api repos/FeodosiiShus/Flint/issues/<n>/dependencies/blocked_by --jq '.[] | select(.state == "open") | .number'` prints something, or whose text says that it waits for an open issue.
- Two tasks that change the same crate go one after the other: the second would conflict with `main` as soon as the first is merged, and that costs it a round.
- If fewer are free than you were asked for, hand out those and say why. Don't fill up from another queue.
- A task has to be small: one behavior, or one part of a feature. Writing ends after 25 minutes. Split a task of more than about 500 changed lines first; above about 800 the writer gives it back by itself.
- Read each issue before dispatch. Put decisions and acceptance criteria missing from the issue in the `task` input. The worker and reviewers otherwise get only the captured title and body, not this conversation.
- Name the affected `crates/<crate>/...` paths so the Ubuntu runner can start building while the worker reads. In `task`, state the behavior to prove, the focused test or test target, and any platform requirement. For Rust use `bash script/local-ci-tests -p <crate> -- <test>` (`-p zed --bin flint` for the app); GPUI behavior needs an interaction test, and a macOS-only test needs a `.config/nextest.toml` macOS selector. Script changes use targeted `script/tests/test_*.py` cases in **Test the scripts**. Label a fix as a bug with its expected failing assertion, not just its symptoms.
- A task that changes `script/`, `tooling/` or another file that checks the code ends with "Human review required" instead of a merge, see step 4. That is expected.
- Sort a new issue into a queue with its milestone. Don't use a label for that: every label on an issue starts a run of this workflow.

### 2. Hand out

One call for the whole batch. It prints the id of the run.

```sh
gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
  -F return_run_details=true -H 'X-GitHub-Api-Version: 2022-11-28' --jq .workflow_run_id \
  -f ref=main -f 'inputs[issue]=<n> <n> <n> <n>'
```

Each issue gets a machine and a pull request of its own, and its jobs and artifacts are named `issue-<n>`. The run reads title and body of each issue once, when it starts: an edit after that reaches only a new call. More inputs:

- `-F 'inputs[task]=@<file>'`: something to add to the issue, or the whole task when there is no issue. Then `-f 'inputs[label]=<short name>'` names it instead of `issue-<n>`. The worker knows nothing of your conversation: write the goal, where to start and how to see that it works.
- `-f 'inputs[ref]=<branch>'`: go on with a branch instead of `main`. It starts with its red checks, or with a whole review if none are red. Name the issue as well, so that the reviewers know what the change is for. If `main` has changed workflows since the branch began, merge `origin/main` into the branch and push that first.
- `-F 'inputs[merge]=true'` (the default): let the factory merge an eligible change immediately after review and **Checks** pass on the same commit. Use `false` for a dry run that may open a pull request but must not merge. Do not set up a second auto-merge or manually approve a merge on behalf of a red run.
- Model and effort: see "Models".

### 3. Wait, and look without touching

Keep the returned run ID and watch it in the background when the token can read checks. A batch result is not the status of each issue: use the per-task jobs below.

```sh
gh run watch <run-id> --repo FeodosiiShus/Flint --exit-status --interval 60
```

A small task takes about 40 minutes with its checks, and up to 80 when it needs the second round. A crate that most others use, such as `util`, `path` or `language`, takes longer: all of them are tested then.

Look once after about 30 minutes, again when a task takes longer than that, and whenever the user asks how the runs are:

```sh
script/agent-watch --stages <run id>
```

It prints once and returns: the jobs and, for each task, only the stages it went through, with their times. A line `=== step <name>: fixes 1 of 3, not counted 0, corrections 0` comes after each step of a round: how many fixes it has used of those it may, how many more it got because only a linter found something, and how often Clippy corrected the code by itself, so that it was checked again. It ends with `proof asked` once the writer was asked to prove a bug fix, and with the verdict once there is one. Tell the user for each task where it is, how long it has worked, and any sign of the table. Normal is one `write` of up to 25 minutes, then `review` twice at once for two or three minutes, then `fix` and a review of the fix. These are the signs that the factory goes wrong:

| What you see                                                   | What it means                                                   |
| -------------------------------------------------------------- | --------------------------------------------------------------- |
| The same stage again and again with nothing between            | The factory is in a loop                                        |
| A `fix` of a few seconds, then a review again                  | The fix changed nothing and was reviewed anyway                 |
| The writer gives up in the first minutes                       | The task leaves something open, or the writer can't start       |
| `The time of this stage is over` after `write` or `review`     | The task is too large, or the model is too slow for this stage  |
| The job "Write the code" is red and no stage began             | The machine, the setup or the model's service failed            |
| A review finds the same thing after every fix                  | The finding isn't told so that the writer can act on it         |

Also then, leave the run alone: the time limits of its jobs end it. Write down the run, the task and what you saw. That is what step 5 starts from.

### 4. Judge every task

How each job ended, and what the red ones and the rounds said:

```sh
gh api --paginate 'repos/FeodosiiShus/Flint/actions/runs/<run id>/jobs?per_page=100' --jq '.jobs[] | select(.conclusion != "skipped") | [.id, .name, .conclusion]'
gh api repos/FeodosiiShus/Flint/check-runs/<job id>/annotations --jq '.[].message'
```

A green "Merge" job can also mean PR-only mode. Report each issue as merged only after GitHub confirms `merged_at` on the pull request named in that job. Otherwise report the pull request or the annotation from "Merge" or the last "Push it and run the checks"; do not redispatch a task that merged already. The reviews are in the artifact `agent-task-<label>-<round>-<attempt>`, where the round is `1`, `1b`, `2` or `2b` and the attempt that of the run, for three days:

```sh
gh api 'repos/FeodosiiShus/Flint/actions/runs/<run id>/artifacts?per_page=100' --jq '.artifacts[] | [.id, .name]'
gh api repos/FeodosiiShus/Flint/actions/artifacts/<artifact id>/zip > <file>.zip
```

In it `history.md` has every review and ends with how the round ended, `live.log` has what the sessions did, and `agent-task.patch` is the change. The branch `agent/<label>-<run id>` has the change too. Read the end of `history.md` once and find out which of these it is:

- **Merged**: done. The run closed the issue.
- **"Human review required"**: the change touches what checks or builds the code or instructs the agents (`script/`, `tooling/`, `.github/`, `.config/`, `.cargo/`, `.agents/`, `.claude/`, an `AGENTS.md`, a `.toml` or `.yml` file at the root), brings in a package, or has 300 files or more. Its review and its checks passed, so don't hand it out again. Read the diff for one thing: does it make a check easier to pass, or change what the task doesn't ask for? Then tell the user and leave it. Otherwise merge it. GitHub doesn't count the checks of a pull request that a workflow opened, so close it and open it again, which starts them in your name, and turn on auto-merge as `ship-change` says:
  ```sh
  gh api -X PATCH repos/FeodosiiShus/Flint/pulls/<number> -f state=closed --silent
  gh api -X PATCH repos/FeodosiiShus/Flint/pulls/<number> -f state=open --silent
  ```
- **"verdict UNRELATED"**: a test fails that the change doesn't break, and the warning of "Push it and run the checks" names it, its job and the reason. Read whether the reason holds. Make an issue for the test and hand it out. Once `main` has the repair, go on with the branch: `issue` and `inputs[ref]=agent/<label>-<run id>`.
- **"The model's service refuses the requests"**: a limit of the key is reached, or the key or the name of the model is wrong. It isn't the task. Hand out nothing more with this model, and tell the user.
- **"The remote refuses the push"**: the change edits a workflow, which a run can't push. Tell the user: the patch is in the artifact, and a person applies it.
- **The machine or the service failed**: hand it out again.
- **The task was unclear or too large**, or the run ended after a few minutes with "The task has to change first": write the decision into the issue, or split it, and hand it out again.
- **"The writer changed nothing"**: the writer ended twice without an edit to a file, so nothing was reviewed or pushed. Read at the end of `live.log` what it did instead. If it didn't find where to begin, name the files in the issue and hand it out again. If it edited and took everything back, for example after a build that failed, that is for step 5.
- **"No proof of the bug fix"**: the change passed review and checks, but no new test failed at an assertion with the code of `main` and passed with the change. Often the test uses a name that the fix adds, so it doesn't compile on `main`, or the bug only exists on macOS. For the first, hand it out again with `issue`, `inputs[ref]` and a `task` that says how to change the test. Otherwise tell the user: only they decide whether it is merged without the proof.
- **The change is nearly right**: hand it out once more with `issue` and `inputs[ref]=agent/<label>-<run id>`.
- **Red twice**: the task or the factory is the reason, not bad luck. Don't hand it out a third time before step 5.

On a Mac, `script/agent-outcomes --from <created> --to <created> --until "$(date -u +%FT%TZ)" --timing` prints all of this as a table for the runs of issues, where `<created>` is what `gh api repos/FeodosiiShus/Flint/actions/runs/<run id> --jq .created_at` prints. It uses `gh pr`, so it doesn't work in a cloud session, and it doesn't count a run that has a `label` instead of an issue.

### 5. Improve the factory

Prepare this while the runs work, for everything you wrote down in steps 3 and 4. A defect of the factory is everything that a better harness would have spared the model: a stage that repeats, a check that comes after 15 minutes of CI although a local one finds it in seconds, an answer that the factory misreads, a reason that nobody was told.

- Find out which step should have caught it. Best is a lint or a line in `script/agent-task` that finds it every time, next a question in `reviewer.md`, last a sentence in `writer.md`. Both texts are next to this file. The sessions get them, the rules for code from `AGENTS.md` and the skill `gpui-test`, but not the rest of `AGENTS.md`.
- Several runs that make the same mistake are one defect. One run that was unlucky is none.
- Write the change yourself with `ship-change`: a test first, in `script/tests`. The factory can't merge changes of itself.
- Try a change of the texts or scripts on a real task before you merge it. In the call of step 2, `-f ref=<branch>` (not `inputs[ref]`) is the branch that the workflow, its scripts and the texts come from, and `inputs[merge]=false` keeps the result out of `main`.
- Compare before and after: how many tasks of a batch were merged, how many rounds and fixes they needed, and how long they took.
- Look at a merged change now and then as somebody who uses it. If something wrong was merged, that is a defect too.

Then take the next batch.

## Models

Writing and reviews default to **DeepSeek V4.1 Flash 1214** on OpenCode Go (`medium` for writing, `high` for review). At OpenCode Go and Command Code this model knows only the efforts `low`, `high` and `max`, and OMP sends `high` for `medium` and for `xhigh`: the default writes at `high`, and only `max` makes it think longer. OMP uses these provider-specific selectors and existing GitHub Actions secrets:

| Provider | OMP selector | Repository secret |
|---|---|---|
| [OpenCode Go](https://opencode.ai/inference/go/v1/models) | `opencode-go/deepseek-v4.1-flash` | `OPENCODE_API_KEY` |
| [Command Code](https://commandcode.ai/models/deepseek-v4-1-flash) | `commandcode/deepseek/deepseek-v4.1-flash` | `COMMAND_CODE_KEY` |
| [Vercel AI Gateway](https://vercel.com/ai-gateway/models/deepseek/deepseek-v4.1-flash-1214) | `vercel-ai-gateway/deepseek/deepseek-v4.1-flash-1214` | `AI_GATEWAY_API_KEY` |

OMP is the only CLI that runs factory stages. On a quota limit it tries the other configured providers in table order and returns to the preferred one after its cooldown expires. The adapters send Bearer credentials only to their own provider. OMP sends `x-opencode-session` to OpenCode Go and `CommandCode-Session-Id` to Command Code. Vercel Token Pass uses the standard model, not the `-ultrafast` variant. OpenCode Go's [workspace privacy settings](https://opencode.ai/docs/console/go#enable-restricted-models) must allow the Global region for this DeepSeek model.

| Task                                       | Add                                                                |
| ------------------------------------------ | ------------------------------------------------------------------ |
| Mechanical, such as a rename or a doc      | `-f 'inputs[effort]=low'`                                          |
| Hard to find out, such as a race           | `-f 'inputs[effort]=max'`                                          |
| Another model writes and reviews           | `-f 'inputs[model]=<name>'`                                        |
| Another model writes, the default reviews  | that, and `-f 'inputs[review_model]=deepseek-v4.1-flash'`           |
| DeepSeek V4.1 Flash 1214 of Command Code   | `-f 'inputs[model]=commandcode/deepseek/deepseek-v4.1-flash'`      |

Unqualified names select OpenCode Go. `review_model` can choose a different configured provider from the writer.

To find out which model is good enough, see [models.md](models.md).

## More

- [split.md](split.md): split a goal that is too large into sub-issues. Read it before you write an issue.
- [pickup.md](pickup.md): let the workflow take approved issues by itself. Only when the user asks for exactly that.
- [models.md](models.md): compare models on the same task, and what is known about them.
- `writer.md` and `reviewer.md` are what the sessions of a run are told. Change them only as step 5 says.
- `script/agent-watch <run id>` without `--stages` prints everything the sessions say until the run ends. It is for a person who reads along.
