# Agents window

The user chose this design from mock-ups on 26 December 2026, after the Claude and Codex apps. Keep it when you add a feature or fix a bug. Change something described here only when the user asks for exactly that, and then change this file and the tests in the same pull request.

The approved pictures are in `design/`: `conversation.webp`, `steps.webp`, `message-field.webp` and `start-page.webp`. Look at them before you change how something looks, and compare your result with them. On a Mac, `bash script/local-ci-tests -p zed --bin flint agents_window_sheet -- --ignored` draws the real window into `target/design-tests/agents-window-*.png`.

Sizes and radii are in `src/design.rs`, what the editor window shares with this one (surfaces, fills, sidebar width, search field) in `crates/ui/src/styles/window_shell.rs`, text styles in `src/text_style.rs`. Views take them from there. Don't write a size, a radius or a surface colour of your own into a view, and don't add a style next to these.

## Conversation

- One centred column, 768 px wide (`design::column()`), with the text 16 px inside it, so that it lines up with the text in the message field. It never gets wider, also not for tables, code or commands.
- What people read and write is `AgentText::Message`: 15 px with 23 px lines. Everything beside it is 13 or 12 px. There are no other sizes.
- Blocks stand 16 px apart. The conversation has no cards. The only surfaces in it are the user's bubble, a question that waits for an answer, and code or output that was opened.
- Surfaces the user acts on are raised, that is lighter than what is behind them (`ui::raised_card`). Only code and output are sunken.
- The background picture stays visible behind the conversation.
- The user's message is a grey bubble at the right, at most 80 % of the column wide. The agent's answer is plain text at the left.

## Steps of the agent

- Neighbouring commands, reads, searches and thoughts are one muted line, such as `Read 1 file, ran 2 commands`. A click opens them. `thread_view/steps.rs` decides what belongs together and words it.
- A line has no icon, no card and nothing at its right edge. Only a running step has a spinner and its time.
- Changed files keep a line of their own with the added and removed lines.
- Never hide in a fold: a call that waits for the user's answer, a plan to approve, subagents, and that a step failed.
- Don't add numbers, speeds or notes under answers or steps.

## Message field

- One card holds the waiting messages, the strip, the pictures, the text and the controls. The start page uses the same card in the same column.
- Each fact has one place. The strip above the text says what the turn does, what runs in the background and which files changed. The line under the card names the folder, the branch and the limits. Everything else about usage is in the tooltip of the limits. Before you show something new, look whether it belongs into one of these, and don't show it a second time elsewhere.
- The controls are the plus button, the mode, the model with its effort, the context ring, a round microphone button for voice input, and a round button to send or stop. What voice input does is said in a line at the top of the card. New actions go into the menu of the plus button, not beside it.
- Pictures are 80 px high in their own proportions. The text keeps a marker such as `[Image #1]` for each, but the user never sees one: `attachments::hide_image_markers` for editors, `attachments::shown_text` everywhere else, titles included.

## Sidebar and title row

- The sidebar lies on the window's frame. The conversation is the only island.
- A session is one line, 32 px high: an icon of its own, the title, then its state or the time. The History and the session switcher show the same icon. The action shows on hover. Changed lines, worktree and branch are in the tooltip. Which agent a session runs with is not shown in the sidebar; the open session names it in its title row beside the agent's logo.
- At most five sessions of a project are listed. A Show more row below them opens the rest in place, and folds it again. The open session, one that works, waits or failed, and one that finished while you were not looking at it are always listed, in their place; the order never changes. Search finds the hidden ones too, and the History is unchanged.
- The title stands at the left edge of the conversation. The buttons in the title row are at its right end: plain icons in dark themes, one light fill with a line before the one that closes in light themes: `RowTitle` and `ActionGroup` from `ui`, drawn in `crates/ui/design/elements/dark/RowTitle.webp`.
- Sessions are named in English, 2 to 5 words, soon after the first message (`src/session_titles.rs`). A name the user gave is never replaced.

## Tests that hold this

`thread_view/composer_tests/steps_tests.rs`, `thread_view/composer_tests/strip_tests.rs` and `sidebar/look_tests.rs` measure all of this in a drawn window. If one of them fails after your change, your change breaks the design: fix the change, not the test.
