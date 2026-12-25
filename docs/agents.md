# Coding agents

Flint has no AI of its own. It runs the command-line coding agents you already use, with your own accounts, in a separate Agents window. Open it with `⌘I` or Window → Agents. The Agents window takes the place and size of the code window, which is hidden, not closed. Press `⌘I` again to swap back.

``⌘` `` goes through all of Flint's windows in turn, with the Agents window last, and opens it if needed. ``⇧⌘` `` goes the other way. Minimized windows are skipped.

> [!WARNING]
> New sessions edit files on their own, and some agents also run commands that they find safe. They ask you about the rest. See [Approvals](#approvals) before you start a session in a folder you care about.

## What to install

Flint finds these programs on the `PATH` of your login shell:

| Agent       | You need                                  | Install                                                                          |
| ----------- | ----------------------------------------- | -------------------------------------------------------------------------------- |
| Claude Code | `claude`, and `claude-agent-acp` or `npx` | `npm install -g @anthropic-ai/claude-code @agentclientprotocol/claude-agent-acp` |
| Codex       | `codex`, and `codex-acp` or `npx`         | `npm install -g @openai/codex @agentclientprotocol/codex-acp`                    |
| Kiro CLI    | `kiro-cli`                                | `curl -fsSL https://cli.kiro.dev/install \| bash`                                |
| omp         | `omp`                                     | `bun install -g @oh-my-pi/pi-coding-agent`                                       |

Agents use the login of their own CLI. If you aren't signed in, the session shows a sign-in card.

If Flint says that Claude Code or Codex was not found although it is installed, check that `npx` or the adapter is on your `PATH` too.

## Start a session

1. Choose the agent, the model and the folder. The folder is filled in with the project you came from in the editor, or else with the one you used last.
2. In a Git repository, choose where the agent works: in the folder itself, in an existing worktree, or in a new worktree. A new worktree keeps the agent's changes away from yours.
3. Type a task, or leave it empty, and press `⌘Enter`.

Flint keeps the list of models of each agent, so it shows at once. It updates the list in the background, at most once an hour while you are on this page, and sooner if you open an older list, installed another version of the agent, or signed in to Codex or omp again. If you have the list open, you see the new models the next time you open it. If the agent doesn't answer, the old list stays, and Retry at the bottom of the list tries again. The first time you use an agent, the list takes as long as the agent needs to start.

For omp, Flint offers the models of Anthropic, OpenAI and OpenCode Go. OpenAI (ChatGPT) are the models of a ChatGPT subscription. An old session with a model of another provider goes on with it.

Kiro CLI loads its models from its service, so its list can take some seconds, also in a session that has just started. If the models don't come, or Kiro doesn't offer the one you chose, the session says so. `kiro-cli chat --list-models` in a terminal shows what Kiro itself gets.

The sidebar lists your sessions, grouped by folder. They are still there after a restart: click one and the end of its conversation shows at once, while its agent loads the rest. A message you send meanwhile goes out when the agent is ready. Double-click a session or press `F2` to rename it.

`⌘N` starts the next session with the folder and the agent of the one you were in, or with the project you just came from in the editor. If that folder was deleted, you get the one used before it. Choose others on the page if you want them.

The Agents window opens the way you left it: with the same session or start page, collapsed folders and text you haven't sent. Images and messages that wait for the end of a turn are not kept. Only the session you see starts its agent; the others start when you open them.

## When a session needs you

macOS shows a notification when an agent finishes, stops because of an error or waits for your answer, unless you are looking at that session. Click it to open the session. It shows only the session's title and what happened, and goes away once you have seen the session. A turn you stop yourself is not reported. macOS asks for permission the first time; you can change it later in System Settings → Notifications.

To turn these notifications off:

```json
{
  "agents_window": { "notifications": false }
}
```

`⇧⌘J` goes to the next session that needs you: first those that wait for an answer, then those that failed, then those that finished. If there is none, Flint says so.

## Close a session

Closing a session stops its agent and moves the session to the history. Flint asks first only if the agent is working.

If the session works in a separate worktree, right-click it in the sidebar and choose Close and Delete Worktree…. Flint first shows what is deleted: the folder, the files in it that Git ignores, such as `.env`, and the local branch if all its commits are on the remote. `main`, `master` and the default branch stay.

Nothing is deleted, and Flint tells you why, while

- another session, or an agent in Flint's terminal, works in the worktree;
- it has changed or new files that aren't committed, or unsaved changes in the editor;
- it has commits that aren't pushed;
- a merge, a rebase or a similar operation isn't finished there, or the worktree is locked.

After a squash merge that deleted the remote branch, Git may no longer find the commits on the remote. Flint then asks GitHub with `gh`. If the pull request is merged and ends with exactly the commit of the worktree, the worktree can go, and the local branch stays. Without `gh`, a connection or a clear answer, the commits count as not pushed.

## Pull request

If the branch of the session has a pull request on GitHub, its number and the state of its checks show above the conversation. Click it to see the checks, open the pull request or read the state again. If checks failed, Ask Agent to Fix adds their names and links to the message field; you send the message yourself.

This needs the [GitHub CLI](https://cli.github.com), `gh`, signed in to your account. Without it nothing shows. Flint only reads, for the session you are looking at: once a minute while checks run, and then not until there is a new commit or you choose Refresh.

## History

The button at the bottom of the sidebar, or `⇧⌘H`, shows the sessions you started in Flint, including closed ones. Search them, open or restore one, or delete it. Deleting also removes the session from the agent if the agent supports that; omp doesn't, so there it disappears only from Flint.

The whole conversation belongs to the agent. Flint keeps the list of sessions and, on your Mac, the end of each conversation, so that it can show it right away. If an agent can't load an old session, this end is all you see of it. Deleting a session deletes it too.

To continue a conversation you started outside Flint, start a session in the same folder and use the history button next to the message field.

## Approvals

A new session starts in the mode in which the agent does ordinary work on its own and leaves the risky actions to you or to an automatic review:

| Agent       | Mode                                                                                                 |
| ----------- | ---------------------------------------------------------------------------------------------------- |
| Claude Code | Auto: Claude decides what is safe. Accept edits if Auto isn't offered, for example by an older model |
| Codex       | Auto review, or Workspace access if that isn't offered                                               |
| Kiro CLI    | Approve for me if Kiro has it turned on for the session, or else Ask before commands                 |
| omp         | Ask before commands: omp reads and edits files on its own. It has no automatic review                |

The drop-down under the message field shows the mode that is really on. In Kiro CLI, Ask for approval there means that your version asks about everything your permission rules don't allow.

To change the mode, use the drop-down, or `⇧Tab`. Modes without any questions, such as Bypass permissions, Full access or YOLO, stay in the list, but you have to choose them yourself for each session, even if they are the default in the agent's own settings. Claude Code offers Bypass permissions only where its settings allow it. A mode such as `plan` that the agent's settings turn on is left alone. A session you open again keeps its mode.

When an agent asks, its question appears as a card in the conversation, and the session gets a warning sign in the sidebar until you answer. In omp, the agents that a task starts don't ask on their own: allowing the task allows what they do.

## Write messages

- `/` lists the agent's commands and `@` adds a file. Codex also has `$` for skills, omp has `^` for models.
- Paste an image to attach it, if the agent accepts images.
- A message you send while the agent is working joins its current turn if the agent supports that. Otherwise it waits above the message field until the turn ends. An image always goes with the message you attached it to. You can edit, remove or send a waiting message at once. An agent's command, such as `/compact`, always waits for the end of the turn. If you stop the agent, waiting messages stay there until you send them.

These work inside a session, not on the page where you start one.

To copy the address of a link in an answer, right-click it and choose Copy Link.

## Keys

| Key               | Action                                  |
| ----------------- | --------------------------------------- |
| ``⌘` ``, ``⇧⌘` `` | Next or previous window                 |
| `⌘N`              | New session                             |
| `⌘W`              | Close the session                       |
| `⇧⌘]`, `⇧⌘[`      | Next or previous session                |
| `⇧⌘J`             | Next session that needs you             |
| `⌃Tab`            | Switch between recent sessions          |
| `F2`              | Rename the session                      |
| `⇧⌘H`             | History                                 |
| `⇧⌘O`             | Open the session's folder in the editor |
| `⌘Enter`          | Start the session                       |
| `Enter`, `⇧Enter` | Send the message, or start a new line   |
| `⇧Tab`            | Change the mode                         |
| `Esc`, `⌘.`       | Stop the agent                          |
| `⇧⌘R`             | Review the changes                      |

## Agents in the terminal

You can also run an agent in a tab of the [built-in terminal](tool-windows.md#terminal). When Flint recognizes the agent running there, the tab shows its icon and the session title.

While the agent works, moving dots appear on its terminal tab and on the tab of its project, even when another project is open. A warning sign means the agent is waiting for your answer. A check mark means it finished while you were elsewhere, and goes away when you open the terminal or the project.

Flint reads this from the terminal title, so it works with the agents that report it there: Claude Code, Codex, Gemini CLI, Qwen Code, Kiro CLI, omp, and Cursor Agent when its `display.showStatusIndicators` setting is on. Claude Code uses the same title when it asks for permission and when it is done, so both show as a check mark.
