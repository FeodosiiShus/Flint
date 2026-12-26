# What the app shows

Taken on 26 December 2026 from the code of `main` at `40083ee4`, without tests. "By hand" are places that build a control, a field or a surface themselves although it should come from `ui`. The names in brackets are functions. When an area has moved, delete its section here.

Most screens already take their buttons, menus, tooltips and dialogs from `ui`: 147 `IconButton`, 170 `Button`, 55 `DialogButton`, 74 `ContextMenu`, 57 `PopoverMenu`, 345 tooltips, 40 `ListItem`, 25 dialogs, and `backdrop_blur` in no screen. So these mostly follow the design as soon as the element does. What is left are the places below.

| By hand | Places | Element for it |
| --- | --- | --- |
| Rows, links, cards and checkboxes that are clickable `div`s | 82 | `ListItem`, `ButtonLink`, `Checkbox`, `Disclosure`, `ResizeHandle` |
| Text fields around an own editor | about 45 | `InputField` |
| Spinners | 25 | `Spinner` |
| Corner radii set in a screen | 60 | the elements, `GLASS_RADIUS_*` |
| Colours written as numbers | 19 | the theme, `styles/` |
| Shadows | 6 | `popup_surface`, `raised_card` |
| Empty states | 10 and more | `EmptyState` |

Beyond that, screens contain about 260 distances and sizes in pixels and 165 lines with `border_1`. Many of them are right (a graph has its own geometry). Look at each when its area moves.

## Windows and their shell

| What the user sees | Where | By hand |
| --- | --- | --- |
| Title row, project tabs, branch, application menu | `title_bar`, `platform_title_bar` | toolbar buttons with a focus outline of their own (`toolbar_widgets.rs`), fetch spinner |
| Sidebar, tabs of a side, `Tool windows` | `workspace/src/tool_window_bar.rs`, `tool_window_header.rs`, `dock.rs` | the search field and the foot button, two colours of a separator |
| File tabs, toolbar, splits | `workspace/src/pane.rs`, `pane_group.rs`, `toolbar.rs` | the drop target, the empty pane |
| Notifications, background tasks | `workspace/src/notifications.rs`, `toast_layer.rs`, `background_tasks.rs`, `notifications` | the progress line (`determinate_fill`, `indeterminate_segment`) |
| Start page, trust question, a file that can't be opened | `workspace/src/welcome.rs`, `security_modal.rs`, `invalid_item_view.rs` | rows of the start page, a checkbox, the frame of the trust question |
| Native questions | `ui_prompt` | – |
| Move to Applications, open a URL, settings migration | `zed/src/zed/` | a spinner, a banner |

## Finding things

| What the user sees | Where | By hand |
| --- | --- | --- |
| The frame of all pickers | `picker`, `picker_preview` | foot row, a spinner, borders of the preview |
| Search Everywhere | `search_everywhere` | the checkbox "Include non-project items" |
| Commands, files, symbols, structure, languages, encodings, line endings, recent projects, go to line | `command_palette`, `file_finder`, `project_symbols`, `outline`, `language_selector`, `encoding_selector`, `line_ending_selector`, `recent_projects`, `go_to_line`, `open_path_prompt` | the field of go to line |
| Find in the file, in the project, text search | `search` | 5 fields (`search_bar.rs` draws them), a spinner, no results |
| Usages | `show_usages`, `lsp_locations` | rows, three toolbar toggles, the header, a spinner, the hint |
| Keys that can follow | `which_key` | – |

## Editor

| What the user sees | Where | By hand |
| --- | --- | --- |
| Completions, code actions | `editor/src/code_context_menus.rs` | rows |
| Hover, signature, documentation | `editor/src/hover_popover.rs`, `signature_help.rs` | – |
| Header of a file in a list of files, sticky lines | `editor/src/element/header.rs` | frame, shadow |
| Problems in the corner, their menu | `editor/src/element/inspection_widget.rs` | level choices |
| Usages and author above code, folds, rename field, change controls | `editor/src/code_lens.rs`, `fold.rs`, `inline_input.rs`, `git.rs` | links, fold marks, the field, a shadow |
| Two sides of a comparison, Markdown beside its text | `editor/src/split.rs`, `split_editor_view.rs`, `text_editor_with_preview.rs` | three handles to drag |
| Markdown, pictures, video | `markdown`, `markdown_preview`, `media_viewer` | tables and code blocks (they are content and keep their own look) |

## Tool windows

| What the user sees | Where | By hand |
| --- | --- | --- |
| Project | `project_panel` | the rename field, two colours of sticky rows |
| Terminal | `terminal_view` | the rename field, a spinner |
| Problems | `diagnostics` | a spinner button in two places |
| Language services and their log | `language_tools` | a banner, rows of the log |
| Changes, commit | `git_ui/src/changes_panel.rs`, `git_panel.rs`, `commit_modal.rs` | rows, the commit field |
| Git log and graph | `git_ui/src/git_log/`, `git_graph.rs`, `git_tool_window/` | rows, filter chips and fields, two splitters, five spinners, console colours |

## Git windows and dialogs

| What the user sees | Where | By hand |
| --- | --- | --- |
| Branches | `git_ui/src/branches_popup/` | rows, a spinner |
| New, rename, update, push, checkout, delete, smart checkout, tag, reset, clone, dates | `git_ui/src/branch_operations/`, `git_log/commit_table/`, `git_log/filter_toolbar/dialogs.rs`, `clone.rs` | 12 fields, 8 radio and checkbox rows, suggestion lists |
| Worktrees, passwords | `git_ui_core` | 5 fields, a list, a spinner |
| Merge conflicts | `git_ui/src/merge_tool/` | confirmation and progress over the dialog, balloon and notes in the viewer, badge, three spinners, links |
| Comparisons, commits, blame | `diff_multibuffer.rs`, `staged_diff.rs`, `unstaged_diff.rs`, `commit_view.rs`, `commit_tooltip.rs`, `blame_ui.rs` and others | controls of a change (twice the same, with a shadow), a spinner |

## Settings

| What the user sees | Where | By hand |
| --- | --- | --- |
| Settings | `settings_ui` | its own `input_field`, `combo_box`, `number_field`, `action_link`, focus outlines in five places, rows of the list at the left |
| Keys | `keymap_editor` | the search field, the field that records keys |
| Extensions | `extensions_ui` | the search field, the card |

## Agents window

| What the user sees | Where | By hand |
| --- | --- | --- |
| Sidebar, history, switcher | `agents_window/src/sidebar.rs`, `history.rs`, `session_switcher.rs` | search field, rename field |
| Conversation, steps, diffs | `thread_view/timeline.rs`, `steps.rs`, `tool_card.rs`, `tool_body.rs` | step lines and file links (approved, stay in the Agents window) |
| Message field, waiting messages, plan | `thread_view/composer.rs`, `activity_bar.rs`, `attachments.rs` | the round button, header of a section, rows of files |
| Questions, permissions, panels of Kiro and omp, models | `elicitation_card.rs`, `permission_prompts.rs`, `kiro_panel.rs`, `omp_panel.rs`, `model_hub.rs` | radio marks, tabs, rows, two spinners |
| Changes and files beside the conversation | `agents_window/src/inspector.rs` | rows, a field |
