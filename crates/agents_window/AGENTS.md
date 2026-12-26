# Agents window

The user chose this design from mock-ups on 26 December 2026, after the Claude and Codex apps. Keep it when you add a feature or fix a bug. Change something described here only when the user asks for exactly that, and then change this file and the tests in the same pull request.

The approved pictures are in `design/`: `conversation.webp`, `steps.webp`, `message-field.webp` and `start-page.webp`. Look at them before you change how something looks, and compare your result with them. On a Mac, `bash script/local-ci-tests -p zed --bin flint agents_window_sheet -- --ignored` draws the real window into `target/design-tests/agents-window-*.png`.

Sizes and radii are in `src/design.rs`, what the editor window shares with this one (surfaces, fills, sidebar width, search field) in `crates/ui/src/styles/window_shell.rs`, text styles in `src/text_style.rs`. Views take them from there. Don't write a size, a radius or a surface colour of your own into a view, and don't add a style next to these.

## Conversation

- One centred column, 768 px wide (`design::column()`), with the text 16 px inside it, so that it lines up with the text in the message field. It never gets wider, also not for tables, code or commands.
- What people read and write is `AgentText::Message`: 15 px with 23 px lines. Everything beside it is 13 or 12 px. There are no other sizes.
- Blocks stand 16 px apart. Text and steps have no cards. The only surfaces in the conversation are the user's bubble, a question that waits for an answer, code or output that was opened, and the cards of files the agent hands over.
- Surfaces the user acts on are raised, that is lighter than what is behind them (`ui::raised_card`). Only code and output are sunken.
- The background picture stays visible behind the conversation.
- A file the agent hands over is a raised card below its answer or step (`thread_view/file_cards.rs`), of one height whatever it shows, and never in a fold. A video does not play in the conversation: it would draw all of it again for every frame.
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
- The controls are the plus button, the mode, the model with its effort, the context ring, and a round button to send or stop. New actions go into the menu of the plus button, not beside it.
- Pictures are 80 px high in their own proportions. The text keeps a marker such as `[Image #1]` for each, but the user never sees one: `attachments::hide_image_markers` for editors, `attachments::shown_text` everywhere else, titles included.

## Sidebar and title row

- The sidebar lies on the window's frame. The conversation is the only island.
- A session is one line, 32 px high: the agent's icon, the title, then its state or the time. The action shows on hover. Changed lines, worktree and branch are in the tooltip.
- The title stands at the left edge of the conversation. The buttons in the title row are bare icons without a background.
- Sessions are named in English, 2 to 5 words, soon after the first message (`src/session_titles.rs`). A name the user gave is never replaced.

## Tests that hold this

`thread_view/composer_tests/steps_tests.rs`, `thread_view/composer_tests/strip_tests.rs` and `sidebar/look_tests.rs` measure all of this in a drawn window. If one of them fails after your change, your change breaks the design: fix the change, not the test.
