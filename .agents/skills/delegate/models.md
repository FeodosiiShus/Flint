# Compare models

Use this to find out whether a model is good enough for the factory, or which of two is better. A model is judged by what it brings to a merge and how long that takes, not by how its answers read.

## How

1. Take three tasks that differ: a feature, a refactoring and a mechanical one. One task says little.
2. Write each task into a file from its issue, so that every model gets the same text and the runs don't wait for each other:
   ```sh
   gh api repos/FeodosiiShus/Flint/issues/<n> --jq '"# \(.title)\n\n\(.body)"' > <file>
   ```
3. Start one run for each model and task, without `issue`, so that nothing is merged and the issue stays open:
   ```sh
   gh api -X POST repos/FeodosiiShus/Flint/actions/workflows/agent-task.yml/dispatches \
     -F return_run_details=true -H 'X-GitHub-Api-Version: 2022-11-28' --jq .workflow_run_id \
     -f ref=main -F 'inputs[task]=@<file>' -f 'inputs[label]=bench-<n>-<model>' \
     -F 'inputs[merge]=false' -f 'inputs[model]=<name>'
   ```
4. Wait and look as in step 3 of `SKILL.md`. Don't help a run.
5. For each run write down: did it end green (a pull request is open, review and checks passed); how many minutes; how many rounds and fixes (`script/agent-watch --stages <run id>`); and if it is red, the reason from the annotation and the end of `history.md`.
6. Sort the reasons. A reason that a better harness would remove, such as a stage that ran out of time or an answer in the wrong form, is a defect of the factory: repair it and run that model again before you judge it. What is left is the model.
7. The runs leave pull requests that say "Closes #<n>". Tell the user which are open. Merge the best one for a task only if they say so, and close the others.

## What to look at

| Sign                                                        | Read it as                                                    |
| ----------------------------------------------------------- | ------------------------------------------------------------- |
| Green in the first round                                    | The model can do tasks of this kind by itself                 |
| Green only in the second round, or after three fixes        | It can, but at twice the time: look which finding came back   |
| The writer gives the task back, or changes nothing          | It doesn't start: the task text, or too weak for this task    |
| `write` or `review` ends with "The time of this stage is over" | Too slow for the limits of the stages                      |
| Its reviewers say PASS where another model's find mistakes  | Don't let it review: give it `inputs[review_model]`           |
| "The model's service refuses the requests"                  | A limit of the key, not the model                             |

A model that OpenCode offers for free is paid for with the requests: its provider may train on them. This repository is public, so that costs nothing here. Say so before you use one on code that isn't.

## What is known

Measured on 2027-01-01, with omp 19.9.2 and Claude Code 2.1.358.

**The verdict.** `muse-ember-1.1` stays the default. `beam-contributor` is the second model that works, for small tasks. `iceman-contributor-free` does not fit the limits of the stages.

| Model                     | What it does                                                                                      | What limits it                                                                                   |
| ------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `muse-ember-1.1`          | Writes the tests and the refactoring that the linters ask for by itself                           | The subscription of OpenCode Go: the week's limit was at 95 % after a day of runs with Claude Code |
| `beam-contributor`        | Three times as fast as muse, and its reviewers do find mistakes                                   | Does the least that answers the task: no new tests, gives a task back instead of splitting a function |
| `iceman-contributor-free` | The same change as the others, 8 to 15 times slower than beam                                     | A write stage of 25 minutes and a review of 8 end before it does                                 |

**One small task in each program**, on a Mac: 15 places in three files of `crates/merge_diff`, cut from issue 895, with the prompt of the write stage. Seconds until the session ended, and the requests it made:

| Model                     | omp               | Claude Code          | OpenCode          | Codex                          |
| ------------------------- | ----------------- | -------------------- | ----------------- | ------------------------------ |
| `muse-ember-1.1`          | 179 (46), 115 (31) | 453 (134), 382 (104) | 207 (60), 212 (58) | 157, 174                       |
| `beam-contributor`        | 47                | 54                   | 185               | stops at the first tool call   |
| `iceman-contributor-free` | 870 (41)          | 549 (30)             | 425 (26)          | the service refuses the request |

With muse and beam all places were gone and the tests of the crate passed in every program. What iceman wrote was not checked. With Claude Code, muse also changed a crate that the task didn't name, in both runs. This is why the sessions run in omp.

**The workflow with Claude Code**, issues 858, 871 and 895 as they are, which are large:

| Model                     | Result                                                                                                                  |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `muse-ember-1.1`          | 858 and 871: the first write stage ran out of its 25 minutes. 895: through the reviews and CI in 43 minutes, then FAIL    |
| `beam-contributor`        | Gave all three back within 5 minutes without an edit: "more than about 800 changed lines"                                 |
| `iceman-contributor-free` | 871: stopped in the middle of the change after 25 minutes. 858 and 895: the first write stage ran out of time             |

Before the changes of that day, 858 took muse 109 minutes and beam 85 minutes for two rounds that ended FAIL, and iceman 80 minutes without a verdict, because its reviewers ran out of time four times.

**The workflow with omp**, the small task of the table above:

| Model              | Result                                                                                                                                       |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `muse-ember-1.1`   | Wrote in 170 seconds, with the refactoring that the linters wanted and new tests. Both reviewers said PASS after 20 and 39 seconds            |
| `beam-contributor` | Removed all places in 194 seconds with green tests, then gave the task back because a linter wanted two functions split. It is asked once now |

What CI said about the change of muse, and a run of iceman, were not in when this was written. No run of that day ended with a pull request, so nothing here says how often a model gets a task merged: measure that next, with issues of the usual size.

Both free models are paid for with the requests, see above.
