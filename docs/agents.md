# Coding agents

Flint has no AI of its own. It runs the command-line coding agents you already use, with your own accounts, in a separate Agents window. Open it with `⌘I` or Window → Agents. The Agents window takes the place and size of the code window, which is hidden, not closed. Press `⌘I` again to swap back.

``⌘` `` goes through all of Flint's windows in turn, with the Agents window last, and opens it if needed. ``⇧⌘` `` goes the other way. Minimized windows are skipped.

> [!WARNING]
> New sessions edit files and run commands without asking you, in the whole system and not only in the project folder. See [Approvals](#approvals) before you start a session in a folder you care about.

## What to install

Flint finds these programs on the `PATH` of your login shell:

| Agent       | You need                                  | Install                                                                          |
| ----------- | ----------------------------------------- | -------------------------------------------------------------------------------- |
| Claude Code | `claude`, and `claude-agent-acp` or `npx` | `npm install -g @anthropic-ai/claude-code @agentclientprotocol/claude-agent-acp` |
| Codex       | `codex`, and `codex-acp` or `npx`         | `npm install -g @openai/codex @agentclientprotocol/codex-acp`                    |
| Kiro CLI    | `kiro-cli`                                | `curl -fsSL https://cli.kiro.dev/install \| bash`                                |
| omp         | `omp`                                     | `bun install -g @oh-my-pi/pi-coding-agent`                                       |

Agents use the login of their own CLI. If you aren't signed in, the session shows a sign-in card.

If omp has no account yet, the card appears after your first message. "Set up omp in terminal" opens a terminal and copies the command: paste it, sign in to a provider in omp, then choose "I've signed in". Flint starts omp again and sends your message. If you close Flint before that, the text of the message is back in the message field next time; images are not kept.

If Flint says that Claude Code or Codex was not found although it is installed, check that `npx` or the adapter is on your `PATH` too.

If the adapter is not on your `PATH`, `npx` runs it the first time. Flint then installs the adapter for itself in the background, about 400 MB for each agent, and starts it directly from then on, also when the npm registry cannot be reached. Flint looks for a newer adapter once a day and uses it from the next start on.

After Flint starts, the agents wait until your login shell has run, for ten seconds at most. You can read the conversation and write a message meanwhile.

## Start a session

1. Choose the agent, the model, the effort and the folder. The folder is filled in with the project you came from in the editor, or else with the one you used last. Its menu offers every project open in the editor window and the folders of earlier sessions.
2. In a Git repository, choose where the agent works in the menu under the message field. **Work in the folder** and **New worktree** are always at the top, also while searching. Below them, the menu searches branch names and worktree paths: type to search all of them, and choose with the mouse or the arrow keys and `Enter`. Without a search it shows the five branches with the newest commits — a branch that already has a worktree shows where that worktree is, and choosing it starts the session there. A worktree without a branch is named after its folder and its commit. Choosing a branch that has no worktree makes a new worktree with that branch checked out, as the menu says, and leaves the folder on its own branch; a branch that exists only on a remote gets a local branch tracking it. If a worktree's folder was deleted, its branch is offered this way and the new worktree takes its place. If the branches could not be read, the menu says why and offers **Retry**. A new worktree keeps the agent's changes away from yours; its form suggests a branch name from the task, and asks for one on the name field when it is empty.
3. Type a task, or leave it empty, and press `Enter`. `⇧Enter` starts a new line.

Flint remembers the agent, and the model and the effort you chose for each agent. A model that Claude Code or Codex switches to by itself, such as to plan with, is shown while it runs but not remembered. The model you choose, including with `/model` when it is the one already running, is remembered; if the agent refuses a model or a failed switch goes back to another session, the model you had chosen before stays. Choosing a model in a stopped session shows it at once and the next start uses it. Your first message waits until the agent is in the model you chose. If the agent refuses it or does not confirm it, the message is not sent: Retry tries the model again, and choosing another model first goes on with that one. The levels of effort depend on the model. The first time you choose a model, they can take a moment to load. A model without such levels has no effort button. If the model doesn't have the level you chose for another one, it uses its own.

Flint keeps the list of models of each agent, so it shows at once. It fetches the lists of all installed agents the first time you open this page, so only the very first list takes as long as the agent needs to start. After that it updates the list of the chosen agent in the background, at most once an hour while you are on this page, and sooner if you open an older list, installed another version of the agent, or signed in to Codex or omp again. If you have the list open, you see the new models the next time you open it. If the agent doesn't answer, the old list stays, and Retry at the bottom of the list tries again.

For omp, Flint offers the models of Anthropic, OpenAI and OpenCode Go. An omp model can be offered by omp and still refused by its provider: when a turn fails because the provider says the model isn't included in its plan, the model stays in the picker after the models that work, with the provider's words beside it, and choosing it does nothing. A successful turn with that model, or restarting Flint, treats it as available again; nothing about it is remembered across restarts. OpenAI (ChatGPT) are the models of a ChatGPT subscription. An old session with a model of another provider goes on with it, and the start page never chooses such a model for a new session.

Kiro CLI loads its models from its service, so its list can take some seconds, also in a session that has just started. If the models don't come, or Kiro doesn't offer the one you chose, the session says so. `kiro-cli chat --list-models` in a terminal shows what Kiro itself gets.

In a window too narrow for the sidebar and the session beside each other, the session gets the whole window and the sidebar gives way; its button then covers the session with the list, and choosing a session — or pressing the button again — brings the session back. The sidebar comes back beside it by itself when the window is wide enough again, as it was left.

The sidebar lists your sessions, grouped by repository. They are still there after a restart: click one and the end of its conversation shows at once, while its agent loads the rest. A message you send meanwhile goes out when the agent is ready. Of a repository you see its five latest sessions; **Show more** under them opens the rest in place, and **Show less** folds them again. The session you have open, and one that works, waits for your answer or failed, and one that finished while you were elsewhere, stay listed even when they are older. Search finds the hidden ones too. Every session has an icon of its own, the same in the sidebar, in History and in the session switcher, and it keeps it after a restart; the sidebar does not say which agent a session runs with. The title of the open session shows the agent's logo and name beside the session's name.

A few seconds after the first message that is not a command, the session gets a short English name that says what it is about. A command, such as `/memory stats`, does not name the session. For omp, Claude Code and Codex, Flint asks for it with one small request to a fast model of the same agent, which counts towards your limits. Kiro CLI names its sessions itself. Double-click a session or press `F2` to give it a name of your own, which stays.

At the right of a session you see how long ago you used it, or a mark: its agent works, waits for your answer or failed. A check mark means that it finished while you were elsewhere. A folded repository shows the mark that needs you most. Point at a session to see its changed lines, worktree and branch. The changed lines add up every file in the Changes tab's chosen range, the same as in the editor's Changes panel: on Uncommitted, the uncommitted files of the folder's Git repository, also ones that you or another session changed, and those of the folder the agent works in, its subagents' worktrees and repositories inside these; on Branch, everything those worktrees changed since their branch left its base, committed or not.

`⌘N` starts the next session with the project and the agent of the one you were in, or with the project you just came from in the editor. If that folder was deleted, you get the one used before it. Choose others on the page if you want them. The + beside a repository in the sidebar starts a session there, and asks you for another one if it was deleted.

The Agents window opens the way you left it: with the same session or start page, collapsed repositories and text you haven't sent. Messages that still waited to be sent are back in the message field of their session, and nothing is sent until you press `Enter`. Images are not kept. Only the session you see starts its agent; the others start when you open them.

An idle session you are not looking at lets its agent stop after two minutes, and the active session of a hidden or covered window after half an hour, to free memory, and stays listed as it was. Its conversation, title, model and mode, draft and place in the conversation stay as you left them; its agent starts again and loads the session when you open it or send a message. A session in the visible window, or one that is working, waiting for your answer, has queued messages, runs background work or has a scheduled prompt, keeps its agent running.

Closing a session stops its agent and moves the session to the history. Flint asks first only if the agent is working. Text and messages that weren't sent are in the message field when you open the session again. If the session never started, or you hadn't sent anything in it, there is nothing to keep in the history: what you wrote goes back to the start page.

If an agent stops working by itself, Retry starts it again in the same session. A message it had not answered yet waits above the message field then, so that you can send it again or remove it. If the conversation has no answer at all, its only message is sent again right away.

## History

The button at the bottom of the sidebar, or `⇧⌘H`, shows the sessions you started in Flint, including closed ones. Search them, open or restore one, rename it from its menu, or delete it. Search looks in the name, branch and project of a session and in what you and the agent said in it, ignoring case; what you type has to appear as it is. Sessions found by the conversation are listed under **In Conversations**, below the others, with the line that matched. Only the end of each conversation that Flint keeps on your Mac is searched: at most the last 60 entries (tool calls count too) and 128 KB. Earlier messages, thoughts and tool output aren't found, nor are sessions for which nothing is saved yet. Deleting also removes the session from the agent if the agent supports that; omp doesn't, so there it disappears only from Flint. Deleting asks by the session's name. Deleting the last session in a linked worktree asks whether to delete the worktree too; its branch stays. A worktree with uncommitted changes is not deleted: the question says so and the worktree stays; commit or discard the changes first. Files that git ignores go with a worktree that is deleted, and the question names them. One with submodules is also kept if a submodule has ignored files or commits that no remote has.

The whole conversation belongs to the agent. Flint keeps the list of sessions and, on your Mac, the end of each conversation, so that it can show it right away. If an agent can't load an old session, or the agent or the session's folder is gone, this end is all you see of it. Deleting a session deletes it too. When you open a session again, the agent tells the whole conversation back, without the status messages and the line with time, tokens and cost that Flint shows under an answer, and without remembering for certain why a call you refused didn't run. Flint puts those back from the end it kept, once and in their turn, and a refused call counts as denied again — also for sessions Flint kept nothing of, whose replay it reads as a refusal. A turn older than the end Flint kept simply has no such line after reopening.

To continue a conversation you started outside Flint, start a session in the same folder and choose Past Conversations in the menu of the plus button.

## Approvals

A new session starts in the mode in which the agent does everything without asking:

| Agent       | Mode                                                     | If that isn't offered              |
| ----------- | -------------------------------------------------------- | ---------------------------------- |
| Claude Code | Bypass permissions                                       | Auto, then Accept edits            |
| Codex       | Full access: no questions, no sandbox, internet included | Auto review, then Workspace access |
| Kiro CLI    | YOLO: every tool runs without a question                 |                                    |
| omp         | YOLO: every tool runs without a question                 |                                    |

> [!WARNING]
> In these modes nothing stops a command that deletes or publishes something. To be asked, choose another mode: Manual or Auto in Claude Code, Auto review or Read-only in Codex, Ask before commands in Kiro CLI and omp.

The page that starts a session has the same drop-down under its message field. The session starts in the mode you choose there, and your first message waits until the agent is in it. If the agent refuses the mode, the message is not sent. Flint remembers the choice for each agent. A mode that the agent doesn't offer any more gives way to the one in the table.

The page shows the modes the agent offered last. For an agent that hasn't run yet, it has only the mode in the table.

A mode you change in the drop-down under a conversation counts for that session only. A session that Kiro CLI's `/spawn` starts gets the mode of the session that asked for it.

Claude Code and Codex leave out the modes that your administrator doesn't allow. Claude Code still asks before a few commands in Bypass permissions, such as one that deletes your home folder, and the deny rules in its settings go on to apply.

omp can only change between YOLO and Ask before commands when it starts. Flint starts it again in the same session, after the current work is done.

The drop-down shows the mode that is really on. In Kiro CLI, the mode beside YOLO is called Approve for me if Kiro reviews commands itself for your account, Ask before commands if it asks about them, and Ask for approval if your version asks about everything your permission rules don't allow.

To change the mode, use the drop-down, or `⇧Tab`. A mode of another kind that the agent's own settings turn on, such as `plan` in Claude Code or a permission profile in Codex, is left alone. A session you open again keeps its mode.

When an agent asks, its question appears as a card in the conversation, and the session gets a warning sign in the sidebar until you answer. These modes only allow tools: questions the agent has for you, such as which plan to follow, still wait for your answer. In omp, the agents that a task starts don't ask on their own: allowing the task allows what they do. The card for an omp task says how many subagents it starts and shows each subagent's name and task.

## Notifications

macOS shows a notification when an agent finishes, fails or waits for your answer while you aren't looking at its session: no Flint window is in front, or the one in front shows something else. The first time, macOS asks whether Flint may send notifications.

Click a notification to open its session. It goes away once you open the session or the question is answered. A turn you stop yourself isn't reported.

To turn notifications off, open Settings and switch off **General > Agents Window > Notifications**, or set `"agents_window_notifications": false`. They need the Flint app: a binary run outside it, as with `cargo run`, shows none.

## Usage limits

The line under the message field shows how much of your subscription is used. Point at it to see when each limit resets, your plan, how full the agent's context is, how fast it writes and what the session cost. Without limits to show, it says "Usage" for you to point at. The speed is in tokens per second and leaves out the time that tools take. `~` stands for an estimate: agents tell the exact number of tokens only at the end of the turn, and Kiro CLI never does. Current versions of the Claude Code and Codex adapters report this themselves. If they have no numbers yet, it says "No usage data". If they could not be read again, for Kiro CLI and omp too, the last numbers stay and "Not up to date, from 14:05" says when they came.

With an older adapter, Flint reads the numbers with the agent's own login. For Claude Code, macOS may then ask you to allow access to the Keychain. To avoid that, update the adapter with the command from [What to install](#what-to-install).

When Claude Code or Codex stops because a limit is used up, the conversation says which limit it was and when it resets, in your time zone, if the agent reports it. Messages that wait in the queue stay there until you go on.

## Write messages

- `/` lists the agent's commands and `@` adds a file or a folder. The agent gets a folder as a link, not its contents. Codex also has `$` for skills, omp has `^` for models. `/` also works in front of text you have already typed. After you choose a command, its hint stays visible while you type its arguments; when the command takes a fixed list of options, the list offers them filtered by what you type, and Enter or Tab inserts one.
- `↑` in the first line of the message field brings back your earlier prompts, without their pictures. `↓` in the last line goes the other way, and ends at the text you haven't sent. You can change a prompt you brought back: `↓` still returns to that text. When you send the prompt, the text comes back to the message field.
- The message field and your sent messages show fenced code blocks, inline code and lists as the agent's answers do. A new line after a closing fence starts at the left edge. In your sent messages, dashes, quotes and dots stay exactly as typed.
- `Enter` sends, also inside a code block. To write a code block, type ```` ``` ```` and press `⇧Enter`: the block opens with the cursor in it and its closing fence below. Text before the fence stays on its own line. Inside the block, `⇧Enter` starts a new line, and `↓` in the last line leaves the block. After the fence you can type a language: the list offers those Flint can highlight, by name, short name or file extension, and `Tab` or a click takes one. Any other word can stay. `@`, `/` and predictive typing are off in code. Code you paste into a block goes in as it is, and the outer fences grow if it contains fences of its own. What is sent is exactly what the field shows.
- Web addresses (`https://…`, `www.…`), mail addresses, `@` mentions and paths of files in the session's folder, such as `src/main.rs:12`, have the colour of links while you write. `⌘`-click one to follow it: a web page asks first, a file opens in the editor. Paste an address over selected words to make them a link, `[words](address)`.
- A click on a web link in the conversation shows where it leads in its menu: the title, the site, the start of the description and the picture, if the page has one. Only your click fetches the page: nothing is loaded because a link is shown or pointed at. Local and private addresses are never asked, no cookies or logins are sent, and there is no preview when you use a proxy or the page takes more than 3 seconds. To turn it off, turn off **Link Preview** in the settings, or set `"agents_window_link_preview": false`.
- The send button says Queue only when the message waits for the turn to end; commands Flint runs itself go out at once. A chosen `/` command replaces the whole first word.
- The plus button has a menu to attach files of any kind and to go on with a past conversation. For omp it also opens Models, Task agents and Session tree. The rest of omp's commands are under More omp commands, and Kiro's, such as its context, under More Kiro commands. You can also paste files, copied in Finder, or drop them on the message field or the conversation. PNG, JPEG, GIF and WebP pictures go along as images and show above the text, where you can remove them. Any other file is mentioned with its path, and the agent reads it from there.
- A command that runs only in omp's terminal shows a line above the message field with a button to open it there; the line goes away with your next message or when you switch sessions.
- Paste a screenshot or a copied picture to attach it. If the agent takes no pictures, the picture stays in the message field with a note, and the message is not sent until you remove it. Selecting all the text and typing over it keeps the pictures: remove a picture with its ×, or with Backspace at the very start of the text.
- A message you send while the agent is working joins its current turn if the agent supports that. Otherwise it waits above the message field until the turn ends. An image always goes with the message you attached it to. You can edit, move or remove a waiting message there, and right-click it to send it at once. Click the conversation and press `Tab` to reach the buttons that move it. While you edit a message, you can paste more pictures into it or remove those it has. An agent's command, such as `/compact`, always waits for the end of the turn, and so does a message with a keyword such as `ultrathink` or `orchestrate`, because the agent acts on keywords only at the start of a turn. Flint colours these words with slowly moving colours in the message field, on the start page and in sent messages; they stand still while the window is not active or Reduce Motion is on, and sent messages stop shimmering after a moment. If you stop the agent, waiting messages stay there until you send them with the button in their row, also when the agent is started again. A message you type after that goes out before them.
- If an agent no longer has the session, for example because Claude Code's process ended, Flint loads it again and sends your message once more. If that fails, the session says why and offers Retry.
- A message you send while the agent waits for an approval refuses that request and tells it what you wrote instead; while it waits for a question that takes a typed answer, your message is the answer. In a question with several fields, Enter goes to the next unanswered one, a single choice takes either an option or your own answer, and the Submit button says how many questions are still unanswered. A typed answer takes files and pictures: use the button beside it, paste, or drop them on the card. A file shows as a chip you can remove, a picture as a thumbnail, and the agent gets their absolute paths, one a line, below what you typed. Pasted pictures are saved in `agent-answer-pictures` in Flint's data folder (`~/Library/Application Support/Flint` on a Mac) when you send the answer, and deleted with the session. Dismissing or stopping a question saves nothing. Numbers, yes-or-no and fixed choices take no files.
- A command that a panel puts in the message field puts your draft back when you send it or clear the field.
- A page request shows its address, opens only web pages, and leaves the address in the conversation to open it again.

The files and pictures also work on the page where you start a session. `@` works there too, and `/` (and `$` for Codex) lists the commands that agent last reported for the chosen folder. Until a session of it has run in that folder since you started Flint, there is no list. `^` needs a running agent.

## Voice input

Press the microphone in the message field or on the start page, speak once it says Listening, and press it again. The words appear at the cursor while you speak, in grey; the last words may still change until you stop. Nothing is sent until you send it, and the shown words are not in your text until you stop: pressing the microphone again, letting go of the shortcut, or `Enter` keeps the final text without sending, and one `⌘Z` then removes the whole dictation. `Esc` removes everything dictated and leaves your draft as it was. The text before and after the cursor stays. It works the same with every agent. With the cursor in the field, `⌘D` does the same: press it to start and again to stop, or hold it while you speak and let go. `⇧⌘D` also works, as before. You can bind another key to `agents_window::ToggleDictation`. While a recording runs, predictive typing offers nothing.

Speech is recognized on your Mac, in the language you speak, without a setting. The model knows 25 European languages, English and Ukrainian among them; see [the model's list](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3). In a sentence that mixes languages, a term from the other one may be written in the sentence's alphabet.

The first time, Flint asks before it downloads the speech model (740 MB). After that voice input needs no network. Audio never leaves your Mac and is not kept. To delete the model, right-click the microphone.

Voice input needs macOS 13.3 or newer and permission to use the microphone, which you can change in System Settings › Privacy & Security › Microphone. One recording takes up to ten minutes. Leaving the field stops it.

## Predictive typing

While you write a prompt, Flint offers the rest of the word, the next word or a phrase you often write, in grey behind the cursor. Nothing is offered while text follows the cursor on its line, and nothing is inserted until you take it. If the offer reaches the end of the line, it is shortened there with …; `tab` still takes all of it. The same offers appear in the box where a waiting message is edited, and `tab` taken there works as here. `tab` when nothing is offered inserts nothing into a prompt; inside a code block it still indents:

| Key                  | What it does                                                      |
| -------------------- | ----------------------------------------------------------------- |
| `tab`                | Takes everything that is offered.                                 |
| `alt-right`          | Takes the next word only.                                         |
| `alt-]`, `alt-[`     | Offer something else.                                             |
| `escape`             | Hides the offer. Press it again to do what `escape` usually does. |
| `ctrl-alt-backspace` | Forgets the offered word, or the word you typed last.             |

On macOS, a misspelled word is offered with its correction, taken with `tab`. The languages installed in macOS are used.

It learns from the prompts you send, with any agent, and the first time from the sessions Flint has stored. English, Ukrainian and Russian have words built in, so they work from the start, also mixed in one prompt. A completion follows the language of its line: a Russian line is not completed with a Ukrainian ending, and the other way round. Once a word is finished, Flint offers its ending only when that longer word is clearly the one you mean; otherwise it offers the next word or nothing. It does not learn code, paths, pasted logs or anything that looks like a password or a token. What it learned stays on this computer.

On the start page, where `tab` otherwise moves on to the buttons, press `escape` first when something is offered.

To forget everything, run `predictive typing: clear learned words` from the command palette. To turn it off, turn off **Predictive Typing** in the settings, or set `"agents_window_predictive_typing": false`.

## Goals

A goal is a condition the agent keeps working towards across turns. The agent itself checks it and decides when it is met; Flint sends your command to the agent as you typed it and shows what the agent prints. Flint doesn't show the state of a goal: there is no indicator above the message field.

| Agent       | Commands                                                                  |
| ----------- | ------------------------------------------------------------------------- |
| Claude Code | `/goal <condition>` sets a goal, `/goal` shows it, `/goal clear` ends it  |
| Codex       | `/goal <objective>` sets a goal, `/goal pause`, `/goal resume` and `/goal clear` control it, `/goal` alone says how to use it |
| omp         | Its `/goal` works only in omp's terminal                                   |
| Kiro CLI    | Has a `/goal` command of its own, described in Kiro's documentation |

Like every command of an agent, `/goal clear` waits for the running turn to end. To stop an agent that works on a goal at once, stop it first. If Codex doesn't offer `/goal`, turn it on with `codex features enable goals`.

When you continue an omp session in its terminal, Flint copies the command you typed to the clipboard: paste it there and press Enter.

## Choose a model with `/model`

In an omp session, `/model` or `/models`, or Models… in the menu of the plus button, opens a card above the message field. It has two tabs:

- **Main model**: the model of this session and of new ones.
- **Subagents**: the model of the agents that omp's `task` tool starts. `Same as the main model` removes your choice of model, not your effort. Some of omp's agents name a model of their own: the card says which, and leads to Task agents, where you can change it.

On the Subagents tab, **Reasoning effort** sets how much these agents think: click it, or press `⌘E`. It offers the levels of their model, and is missing for a model without any. `Agent's default` leaves the choice to each agent. With `Same as the main model` you can still set an effort of their own: the agents then use the main model saved in omp's settings. Choosing another model keeps the effort, and omp uses the nearest level the model has. The agent that starts a task can ask for another effort for it.

omp 19.8.5 and later don't let subagents think harder than the thread that starts them, and run them with thinking off in a thread whose effort is off. The card says so when this applies. To let them use the effort you chose, run `omp config set task.capEffortAtParent false`.

Type to search, move with the arrows, and press `Enter` to take the model or `Esc` to close. `←` and `→` change the provider while the search field is empty, and `Tab` switches between the two tabs.

With a model name, such as `/model opus`, the command goes to omp. In sessions of the other agents, `/model` and `/effort` without a value open the model and effort menus under the message field, even when the agent has commands of those names; with a value they go to the agent.

In omp, these commands without anything after them open what Flint has for them:

| Command       | Opens           |
| ------------- | --------------- |
| `/agents`     | Task agents     |
| `/extensions` | Extensions      |
| `/tree`       | Session tree    |
| `/effort`     | The effort menu |

An open panel of omp or Kiro takes the keyboard: `←` and `→` move between its tabs, `↑` and `↓` move through its entries, `Enter` uses the selected entry, and `Esc` closes the panel and returns the keyboard to the message field. Kiro opens its panels with `/context`, `/mcp`, `/tools`, `/hooks`, `/prompts`, `/knowledge` and `/rewind`.

## Follow the work

Above the message field you see what the session is busy with: how long the agent has worked, what runs in the background and how many files changed. Click the files to list them. The plan and the subagents have a card of their own, which folds while a question waits for your answer.

- **Plan**: the agent's to-do list, and how much of it is done.
- **Subagents**: the agents that the agent started, what each one does now and how long it has worked. Click one to read its whole conversation in the place of the main one, and Back or `Esc` to return. It stays there until your next message. There you also see the model and effort it runs with, where the agent reports them. Stopping the agent leaves Claude Code's subagents in the background running, and each has its own Stop button there. If omp keeps its sessions in a folder of your own, you see only the last tools and the result.
- **Files**: the files of the Changes tab's chosen range. On **Uncommitted**, every uncommitted file of the folder's Git repository, the same as in the editor's Changes panel, also one that you or another session changed; that covers the folder the agent works in, its subagents' worktrees and repositories inside these. On **Branch**, everything those worktrees changed since their branch left its base, committed or not. A renamed file shows once, as `old → new`, with only the lines that differ counted; if it moved to another folder, both folders are named, and `.` is the session's folder. A file leaves the uncommitted list when it is committed or back to what is committed; a commit, a stash, a reset or a checkout changes the list at once.

Below a finished answer that changed files, a card shows "N changed files" with the added and removed lines in total, and a row for each file with its path, its own line counts, and whether it was added, deleted or renamed; click a file's name to open it (a deleted file can't be opened). Click a row, or Tab to it and press `Enter`, to unfold or fold the diff that the turn made to that file, in the conversation; several rows can be unfolded at the same time, and the diff stays the turn's own even after the file changes again. A turn that changed nothing has no card, and a stopped or failed turn has one if it changed something. The card only says what changed during the turn, never by whom: edits made by hand in the same folder during the turn are included. Ignored files and untracked files over 2 MB are left out. Cards aren't kept when the session is opened again.

Outside a Git repository there is no list of changed files; the steps in the conversation still show each edit. A file that an agent changes in a folder Flint does not follow is not listed.

In the conversation, the commands, reads, searches and thoughts between two answers are one line, such as "Read 1 file, ran 2 commands". A step that stands alone names what it did: a command as "Ran `git status`", a search by its words, a page by its address and another tool by its name. Click it to see each step, and a step to see the whole command and its output. While the agent works, the line names the step that runs now. A step that waits because another one needs your answer says so, such as "Waiting to edit src/two.txt". Changed files have a line of their own, a step that failed is counted in red, and a question is always in sight. A command that Flint can't put into words is shown as it is. A step that you stopped or didn't allow says Stopped or Denied. Pictures that a step returned, such as screenshots, are there too. A click on the name of the file opens it at the line that the agent worked on. The line under the message field names the folder and the branch that is checked out there now. Kiro CLI hooks stay inside the step line they run with; only a hook that failed or blocked a step is named on the line without opening it. Hooks that run on their own are a line such as "Ran 2 hooks"; click it to see each hook and its status.

When the agent goes to work in another worktree or folder, that line, the tooltip of the title and the tooltip in the sidebar name that one and its branch, until the agent comes back. Point at the folder under the message field to see its full path. The session stays in its project in the sidebar. The file tree, the files opened from it, the Changes panel and the files `@` offers follow the session to that folder, and Changes names files relative to it. Flint goes by what the agent reports and by the files it changes, so how soon it shows depends on the agent:

| Agent       | Flint follows it                                                                 |
| ----------- | -------------------------------------------------------------------------------- |
| Codex       | with each command it runs in another folder                                      |
| Claude Code | after each command of its shell, and when it enters or leaves a worktree itself  |
| omp         | with its commands, also after `/move` and `/wt`                                  |
| Kiro CLI    | only by the files it changes: Flint doesn't yet receive its folder               |

For Claude Code, Flint adds a hook to the sessions it starts, which runs beside your own and writes the shell's folder to a temporary file. Claude Code puts its shell back after a `cd` that leaves the folders it may use; then the agent counts as still in the session's folder. Kiro CLI reads hooks only from your own and the project's files, which Flint doesn't change.

The folder isn't saved. After a restart Codex's shows with the loaded conversation, but Claude Code doesn't repeat which worktree it entered: it shows with its next command.

When the connection drops or the model's servers are overloaded, Claude Code, Codex and omp send the request again by themselves. Meanwhile the end of the conversation says that the agent retries and why, until the answer goes on.

Work that goes on in the background is shown in its step and above the message field, with a Stop button where the agent lets Flint stop it; a message you send meanwhile gets a new answer at once, and in omp the conversation says when that answer waits for the background work. Pictures you sent stay with their messages when you open the conversation again.

A path in an answer, such as `src/main.rs:12` or `package.json`, is a link if the file exists: click it to open the file at that line in the editor, which opens the session's folder as a project. A link to a heading in the same answer, such as `[Tables](#tables)`, scrolls the conversation to that heading.

The same holds for what you send. A path needs no backticks, and `@` mentions, web addresses that start with `www.` and mail addresses are links too. A code block may also start after text on the same line, as in ``see this ```rust``, if a line of three backticks closes it. What the agent receives, and what you copy, is the text as written.

Answers may use simple HTML: line breaks, bold, italic, struck, raised and lowered text, keys, links, paragraphs, headings, lists and tables. Raised and lowered text shows as small characters, such as x² and H₂O; where one of the characters has no small form it shows as `x^(ab)` or `x_(ab)`. `<details>` shows open, with its summary as the first line, and comments are hidden. Other tags, such as `<script>`, stay visible as text, and nothing is run or loaded. HTML in your own messages stays as typed.

Tables and code adjust to the width of the window. A table of up to four columns fits it: long paths and code in its cells wrap. A wider table scrolls sideways. A line of code that is wider than the column scrolls sideways too; the button next to the copy button wraps it. A link or a path that doesn't fit the rest of a line moves to the next one as a whole.

A click on a web or mail link from the agent asks what to do: **Open in Browser**, which `Enter` picks, or **Copy Link**. `Esc` or a click elsewhere closes the menu. A right click on the link offers both too.

Text in your messages, commands and output can be selected and copied with the menu like an answer. Long messages start folded under Show more, and pictures you sent stay above their message.

In a long conversation, a narrow rail stands at the right edge of the conversation, left of the scrollbar, whenever there is room beside the text for it and the conversation is taller than the view. It has one short mark for each message you sent, one above the other in the middle of the height; the mark of the message at the top of the view is lit and changes as you scroll. With more messages than fit over that height, an even selection of them gets a mark, always including the first, the last and the one in sight, and the marks never overlap. Point at a mark to see the beginning of that message and of its answer beside the rail; a message made only of pictures says "Image", and one without an answer yet shows only itself. The preview goes away when the pointer leaves the rail, and after a click. A click on a mark puts that message at the top of the view, and stays there while the agent writes; **Jump to latest** still brings you back to the end. The rail can also be reached with the keyboard: `Tab` there, `↑` and `↓` move between the marks and show each one's preview, beginning at the mark in sight and stopping at the first and last one, `Enter` jumps to the chosen message, and `Esc` returns to the message field and closes the preview. If the rail goes away while it is focused, such as in a window made narrower, the focus goes to the message field. There is no rail with fewer than two of your messages, when the conversation fits the view, when the window is too narrow for the room beside the text, or in the view of a subagent; after opening a session or making the window wider or narrower, the rail appears or goes by itself. `⇧PageUp` and `⇧PageDown` go to the previous and next of your messages.

`⌘F` finds text where the keyboard is: in the conversation, or in the changes panel where it searches the changes you see. In the conversation it also finds the command, the output and the thought of a step you have opened; folded steps are left out, and folding one while the search is open takes its matches away. `Enter` or `⌘G` goes to the next match, `⇧Enter` or `⇧⌘G` to the previous one, and `Esc` closes the bar. Elsewhere `⌘F` still searches the sessions. What you type or paste after a click on the conversation goes to the message field.

### Diagrams

A ```` ```mermaid ```` block of the agent, in an answer, a thought, a plan or a subagent, is drawn as a diagram in the colours and the font of your theme. Flint draws flowcharts, sequence, class, state, ER, gantt, pie, mindmap, timeline, git graph, user journey, quadrant and XY charts; other kinds stay code. It is as wide as it needs and never wider than the conversation. While the agent is still writing the block you see its source, and the diagram takes its place once the block is closed. Point at a diagram to copy its source or to switch between the diagram and the source. Click it to see it large, with the same zoom and keys as a picture. Copying an answer as Markdown gives the source, and `⌘F` shows the source of a diagram that has a match. A closed block in your own message is drawn too.

Limits: a source over 32 KB, a diagram that takes too long and one with a mistake stay code, with a short note. Diagrams are drawn on your Mac: nothing is loaded from the network or from files, links in them don't open, and pictures inside a diagram are left out. A diagram can't change its colours or font with an `init` directive. Not every feature of Mermaid looks exactly as on mermaid.live.

### Formulas

Formulas in TeX that the agent writes are drawn: `$…$` and `\(…\)` within a line, `$$…$$`, `\[…\]` and ```` ```math ```` or ```` ```latex ```` blocks on lines of their own, in the colour of the text. A wide one scrolls sideways. When in doubt it stays text, so prices such as `$5 and $10`, `$HOME` and code are not touched; what can't be drawn, and your own messages, stay as typed. Copying gives the source with its dollar signs.

### Files from the agent

A file that the agent hands over shows below its answer or step. A picture, including an SVG, shows as it is and a video as its first frame, several of them side by side; point at one for its name and size. Anything else is a line with an icon, its name and its size. This covers files the agent's tools send, such as Claude Code's file sending, and pictures, videos, sound, documents and archives that an answer links to or names by path. Links to source files stay plain links.

Click a picture, one you attached or sent too, to see it large over the window: `←` and `→` go through the pictures of that message, and `Esc`, the cross or a click anywhere outside the picture close it. A small picture is not enlarged. Pinch, `⌘`-scroll or `⌘+`/`⌘−` zooms around the pointer, a double click switches between fit and 100%, and dragging or scrolling moves a zoomed picture; the buttons and percentage at the top show and change the zoom, which resets on another picture. `⌥⇧⌘I` shows the pictures attached to the message you are writing. Click a video to open it beside the conversation, where it plays with sound. PDFs, office documents, archives and sound open in the app your system uses for them, other files in the editor. Flint looks at the file a link really leads to: if that is of another kind, it is only shown in its folder. Right-click a file to open it in the editor, show it in Finder or copy its path. Its line says when a file is gone or can't be read. In the viewer, a picture that came from a file shows that file's name, a pasted one says Image, and a picture that can't be shown says it is not a valid picture, can't be read or no longer exists. A file on the web is only opened when you click it.

Limits: videos don't play in the conversation itself, and pictures larger than 32 MB show as a line. A path written as plain text has to start with `/`, `~/`, `./` or `../` to show as a file.

### Pages the agent wrote

On macOS 13.3 or later, a code block of an answer that holds a whole HTML page or an SVG picture has a button beside its copy button that opens it rendered. The code stays where it is. An `.html` file the agent hands over offers **Open Rendered** in its menu. The block has to be finished, and a fragment such as a single `<div>` gets no button.

The page opens in a window of its own, light or dark as your theme is. Close it with Esc or ⌘W.

Flint treats the page as untrusted. Its own scripts run, so charts work, but:

- It has no network. Whatever it needs has to be in the page itself, images and fonts as `data:` URLs.
- It cannot read files, not even those beside it, and nothing it stores outlives the window.
- It cannot reach Flint, open windows, download, print, or use the camera, microphone or location.
- A web link you click shows where it goes and asks whether to open it in your browser or to copy it.

A file larger than 8 MB is not opened.

### Review the changes

`⇧⌘R` opens a panel with the changed files and the files of the session's folder. The **Changes** tab at the top shows how many changed files it lists, and chooses the range: **Uncommitted** lists every uncommitted file of the folders Flint follows, the same as in the editor's Changes panel, including files that you or another session changed, with the files of the session's folder first; **Branch** lists everything the branch changed since it left its base, committed or not, with those files' line counts in the header, the strip above the message field and the review count in the title row. Outside a repository it says "No Git repository"; with nothing uncommitted but commits on the branch it says "No uncommitted changes" and names how many commits are on the branch, with **Show Branch Changes** to show them; with no commits and nothing uncommitted it says "No uncommitted changes". It shows the changes in the editor's own diff view: select and copy text, fold a file by its header, show more context, and choose **Unified** or **Split** above the diff to show one column or two side by side when the panel is wide enough (Split waits for its minimum width; `⌘`-click its button to change that width, and **Collapse All** above the diff folds every file and becomes **Expand All**). Where there are no lines to show, the file's row says why: it is not a text file, is too large, is empty or still compared, only its line endings changed, or has no text changes. Click a file's name or **Open File** to show the whole file in a tab of the panel with its changes in place and **Previous Change** and **Next Change** at the top. **Uncommitted Changes** opens those files in the editor, and **Commit…** beside it opens the commit window over the Agents window for the folder the session works in now, on its branch; choose the files and write the message there and commit as you would in the editor. While the agent is still working, Flint says so before committing, because its files may still change. The button is disabled, with the reason in its tooltip, when nothing is uncommitted or the folder is not in a Git repository. `Tab` or `Shift+Tab` reaches it in the header, and `Enter` presses it; after the window closes the focus is where it was and the list of changes is read again. `⌘K` keeps doing what it did in the Agents window. In the tree, `A` stands for an added file, `M` for a changed one and `D` for a deleted one. While the panel is on screen, its open files and folders follow the disk, whichever program changes them. A file with unsaved changes in the editor shows the text that the editor has. A file that was renamed or moved within the session's folder stays open under its new name, unless it went deep into a folder of more than 20,000 files. The name of a deleted one is crossed out.

- Drag the edge between the conversation and the panel to resize it, and double-click the edge to get the usual width back. The panel keeps its share of the window, also when you hide the sidebar. **Expand Panel** beside the tabs gives it the place of the conversation until you click **Restore Panel**. A question from the agent brings the conversation back until you answer it. In a narrow window the panel covers the conversation anyway.
- The tree shows only when you ask for it: opening the panel with `⇧⌘R`, resizing the window or hiding or showing the sidebar does not change whether it is shown. **Browse Files** in the session's header opens the panel with the folder's tree, adds the tree to an open panel that has none, and takes the tree away when it is on screen; if Browse Files opened the panel itself, it closes the panel too. The close button in the **Files** header above the tree's search field hides only the tree.
- Folders with only one folder inside fold into one row such as `src/deep`; unfold them with a click or `→`, and fold them again with `←`. The tree shows indent guides when the editor's project panel setting does, dims ignored files, marks added, changed and deleted files with a letter and their colour, and shows how many files changed in a folded folder and `+added −removed` beside changed files. A deleted file keeps a struck-out row in its folder even when the folder is gone and opens the text it had. Point at a row for its path and changes. The file open in the panel is marked, and opening a file elsewhere opens its folders and scrolls to it when `project_panel.auto_reveal_entries` is on.
- Drag the edge beside the tree to make it wider or narrower, or double-click the edge to return it to the default width. The width is kept for all sessions and after a restart. In the **Files** header are **Changed Files Only**, **Select Opened File**, **Collapse All** and **Hide Files**, with the search field below. **Changed Files Only** lists just changed files and their folders, all unfolded; **Collapse All** here folds the tree.
- To find a file, click the plus sign beside the tabs and type part of its name, path or a few letters in order; matches are ranked best first and their letters are marked in bold. `↑` and `↓` choose a file, `Enter` opens it, `Esc` clears the field and `←`/`→` move the cursor while the field has text. Clicking a row chooses it too; `←` collapses a folder or goes to its parent, `→` opens it or goes to its first row, `space` opens it, `⌘←` folds everything, `F2` renames, `⌘⌫` moves to the Trash, and `⌘C` copies the selected rows' paths as text (`⌥⌘C` copies the full paths and `⌥⇧⌘C` the paths relative to the folder the agent works in). An open search looks for files that came or went after each command of the agent and when you come back to the window. A search that finds nothing says so.
- `⌘F` in the panel searches the changes you see, also across all files of the Changes tab, and `Esc` closes the search bar; while it is open, the bar holds only the search field and its controls, and **Collapse All**, **Unified** and **Split** stay above the diff. In a side-by-side diff it searches the column you used last.
- Right-click a row of the tree to make a file or folder, rename, duplicate or trash it, copy its path, reveal it in Finder or open a terminal there. **Add to Message** mentions it in the message field; dragging it onto the conversation does the same. Select several rows with `⌘`-click or `⇧`-click. Flint asks before it moves anything to the Trash, and leaves a file alone that has unsaved changes in the editor.
- Right-click the changes or a file's header to copy the selected text or the file's path, to add the clicked line or selection to the message with its path, line numbers and text (marked as removed, or as the old version in the left column of **Split**), to reveal the file in Finder, or to open it in the panel or in Flint, which opens the session's folder as a project and goes to the line you clicked for a change.
- Right-click a line of the diff (or select several lines first) and choose **Add Note**, press `⌘⌥N` with the cursor in the diff, or click the `+` in the gutter of the line (for the selection, if one covers it) to write a note at that line. The `+` and **Add Note** also work in the left column of **Split**, whose notes are marked "(old version)" when sent. A field opens below the line: `⌘↩` saves the note, `Esc` cancels, and an empty note is not saved. The saved note stays visible below its line. **Edit** or a double-click on a saved note opens its field again with its text and the cursor at the end; `⌘↩` saves it, `Esc` gives back the text from before, and saving an empty text deletes the note. **Delete** removes a saved note at once. Both buttons show when the mouse is over the note and are reached with `Tab`. While there are notes, a **Send 1 Note** or **Send N Notes** button above the diff sends them all as one message — for each note, its place and the text of its lines, exactly as **Add to Message** writes them, then the note itself. This waits in the queue while the agent works and leaves the text in the message field untouched; sent notes then disappear, so they cannot be sent twice. If the message cannot be handed over, the notes stay and the conversation says why. Notes belong to the session you wrote them in — another session never shows them — and they do not survive a restart of Flint. A note whose line or file is gone from the diff is listed above the diff under **Outdated notes**, with its place, the line it was written for and **Delete**; it still counts and is sent, and when its line comes back it is below its line again. A file's header in the diff and its row in the changed files list show how many notes the file has — click the number to go to its first note.

## Keys

| Key               | Action                                  |
| ----------------- | --------------------------------------- |
| ``⌘` ``, ``⇧⌘` `` | Next or previous window                 |
| `⌘N`              | New session                             |
| `⌘F`              | Find in the conversation or the changes panel, or search the sessions |
| `⌘W`              | Close the session, or the open tab of the changes panel while the keyboard is there |
| `⇧⌘]`, `⇧⌘[`      | Next or previous session                |
| `⌃Tab`            | Switch between recent sessions          |
| `F2`              | Rename the session                      |
| `⇧⌘H`             | History                                 |
| `⇧⌘O`             | Open the session's folder in the editor |
| `Enter`, `⌘Enter` | Start the session, or send the message  |
| `⇧Enter`          | Start a new line                        |
| `⇧Tab`            | Change the mode                         |
| `⇧PageUp`, `⇧PageDown` | Previous or next of your messages  |
| `↑`, `↓` in the rail | Move between your messages in the rail at the right of the conversation, and see each one's preview |
| `Enter` in the rail | Jump to the message chosen in the rail |
| `Esc` in the rail | Return to the message field, closing the preview |
| `↑`, `↓`          | Earlier prompts, in the first or last line of the message |
| `⌘Y`, `⌘⌥Y`       | Allow the first waiting approval once, or always |
| `⌘⌥Z`             | Refuse the first waiting approval       |
| `1`–`9`           | Pick an option of the open question while the message field is empty |
| `⌥1`–`⌥9`         | Pick an option of the open question anywhere |
| `Esc` in a question | Return to the message field          |
| `Esc`, `⌘.`       | Stop the agent                          |
| `⌘D`               | Start or stop voice input, or hold to speak (`⇧⌘D` also works) |
| `⇧⌘R`             | Review the changes                      |

## Agents in the terminal

You can also run an agent in a tab of the [built-in terminal](tool-windows.md#terminal). When Flint recognizes the agent running there, the tab shows its icon and the session title.

While the agent works, moving dots appear on its terminal tab and on the tab of its project, even when another project is open. A warning sign means the agent is waiting for your answer. A check mark means it finished while you were elsewhere, and goes away when you open the terminal or the project.

Flint reads this from the terminal title, so it works with the agents that report it there: Claude Code, Codex, Gemini CLI, Qwen Code, Kiro CLI, omp, and Cursor Agent when its `display.showStatusIndicators` setting is on. Claude Code uses the same title when it asks for permission and when it is done, so both show as a check mark.
