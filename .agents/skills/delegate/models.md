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

## Factory model

Writing and reviews use DeepSeek V4.1 Flash 1214 through OMP. Use the [provider-specific selectors](SKILL.md#models). When comparing models or providers, check the run log for `retry_fallback_applied`: a stage that switched provider is not a measurement of the requested route alone.
