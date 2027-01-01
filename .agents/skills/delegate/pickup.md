# Let the workflow pick up issues

Off unless the repository variable `AGENT_PICKUP` is `true`. Only the owner of the repository turns it on and approves issues: each automatic task spends the limits of the paid model, and merges by itself.

Your `gh` may act as the owner, but that is no approval: never set `AGENT_PICKUP` or the label `agent-ready` unless the user asks for exactly that.

- On: `gh variable set AGENT_PICKUP --body true`. Off: `gh variable delete AGENT_PICKUP`. Both are also in Settings, "Secrets and variables", "Actions", "Variables". Tasks that run already aren't stopped by that.
- Approve: put the label `agent-ready` on an open issue. The label is taken off when the task starts. A task that fails isn't taken again until the owner puts the label on again.
- At most two picked up tasks run at once, so a third keeps its label. A blocked issue and one that runs already keep theirs too. Take what is waiting with `gh workflow run agent-task.yml -f pickup=true`.
- A title or text that changed after the label was put on needs a new approval: take the label off and put it on again.
- The run of a label is `Agent task: <issue>`, the one of that command `Agent task: pickup`. The summary of the job "Pick up" says why an issue didn't start.
