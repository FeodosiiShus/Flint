# Moving the screens to the shared elements

One area is one pull request and one session. No two areas share a file, so all areas of a wave can run at the same time.

## For every area

1. Read `../AGENTS.md`, `elements.md`, and the section of the area in `inventory.md`.
2. Write the tests first: every control of the area is reached with the mouse and the keyboard, does the same as before, and hovering moves nothing. Follow the `gpui-test` skill.
3. Replace what is built by hand. Change no behaviour, no key and no text.
4. Add a picture of the screen, dark and light, as a test like `draws_the_windows_of_the_design_pictures` in `crates/zed/src/zed/design_tests/design_picture.rs`, and compare it with the approved pictures. It runs on Ubuntu in CI and on macOS with the app (`[profile.macos]` in `.config/nextest.toml`). Use made-up data only.
5. Check `Performance`: at most 3 % slower than `main`.
6. Delete the section of the area from `inventory.md`.

If an element lacks something, change `ui` in a pull request of its own first. Two areas must not extend the same element at the same time.

## Order

The elements come first, in this order. Each group ends with its pictures.

| Group | Elements | Waits for |
| --- | --- | --- |
| 1 | buttons, links, toggle groups, tooltip surface | #203 |
| 2 | fields, checkbox, switch, radio, dropdown | 1 |
| 3 | rows, trees, tables, resize handle, scrollbar | #203 |
| 4 | menus, popovers, dialogs, notifications | 1 |
| 5 | spinner, progress, empty and error state, banner, chip, keys | #203 |

Then the areas. The files that are too long are split first, into modules of the same crate (`docs/structure-plan.md`). **An area starts when none of its files has a rule of its own in `loq.toml` any more**, so that nobody has to merge a moved file:

```sh
grep "<the folder of the area>" loq.toml
```

Where a table names no split, this still applies.

### Wave 1

| Area | Files | Elements | Waits for |
| --- | --- | --- | --- |
| Git dialogs | `git_ui/src/branch_operations/` without `compare_view.rs`, `git_log/commit_table/*_dialog.rs`, `git_log/filter_toolbar/dialogs.rs`, `clone.rs`, `git_ui_core/` | fields, radio, checkbox, buttons, dialog | groups 1, 2, 4 |
| Merge conflicts | `git_ui/src/merge_tool/`, `conflict_view.rs` | dialog, banner, spinner, table, links | groups 1, 3, 4, 5 |
| Extensions | `extensions_ui/` | search field, card, empty state, chip | groups 1, 2, 5 |
| Keys | `keymap_editor/` | search field, table, dialog, empty state | groups 1 to 5 |
| Pickers | `picker/`, `picker_preview/`, `command_palette/`, `file_finder/`, `project_symbols/`, `outline/`, `language_selector/`, `encoding_selector/`, `line_ending_selector/`, `recent_projects/`, `go_to_line/`, `open_path_prompt/`, `which_key/` | rows, field, empty state, spinner | groups 2, 3, 5, #213 |
| Usages | `show_usages/`, `lsp_locations/`, `search_everywhere/` | rows, toggles, checkbox | groups 1 to 3 |
| Problems and language services | `diagnostics/`, `language_tools/` | spinner, banner, empty state, dropdown | groups 1, 4, 5 |
| Terminal | `terminal_view/` | field, spinner, scrollbar | groups 2, 3, 5 |
| Start page and notifications | `workspace/src/welcome.rs`, `security_modal.rs`, `invalid_item_view.rs`, `background_tasks.rs`, `notifications.rs`, `toast_layer.rs`, `notifications/`, `ui_prompt/` | rows, dialog, balloon, progress | groups 1, 3, 4, 5 |
| Windows of the app itself | `zed/src/zed/move_to_applications.rs`, `open_url_modal.rs`, `migrate.rs` | dialog, field, banner, spinner | groups 1, 2, 4, 5 |

### Wave 2

| Area | Files | Elements | Waits for |
| --- | --- | --- | --- |
| Changes and commit | `git_ui/src/changes_panel.rs`, `git_panel.rs`, `commit_modal.rs`, `commit_context_menu.rs` | rows, checkbox, field, empty state | #211, #213 |
| Branches | `git_ui/src/branches_popup.rs`, `branches_popup/`, `branch_picker.rs`, `stash_picker.rs`, `repository_selector.rs`, `picker_prompt.rs` | rows, spinner | #213 |
| Git log | `git_ui/src/git_log/` without the dialogs of wave 1, `git_tool_window/`, `git_log.rs` | rows, table, fields, resize handle, spinner | groups 2, 3, 5 |
| Git graph | `git_ui/src/git_graph.rs`, `git_ui.rs` | rows, field, spinner, split button | the split of these files |
| Comparisons | `git_ui/src/*_diff.rs`, `diff_multibuffer.rs`, `diff_tabs/src/multi_diff_view.rs`, `diff_tabs/src/text_diff_view.rs`, `solo_diff_view.rs`, `commit_view.rs`, `commit_tooltip.rs`, `blame_ui.rs`, `branch_operations/compare_view.rs` | one bar for a change instead of two, rows, spinner | groups 1, 3, 5 |
| Settings | `settings_ui/` without `page_data.rs` | delete its own field, combo box and number field; rows, links | groups 1 to 3, #216 |
| Search | `search/` | fields, toggles, empty state, spinner | groups 1, 2, 5, the split of `project_search.rs` |
| Title row | `title_bar/`, `platform_title_bar/` | buttons, menus | groups 1, 4 |
| Panes and sides | `workspace/src/pane.rs`, `pane_group.rs`, `dock.rs`, `toolbar.rs`, `tool_window_bar.rs`, `tool_window_header.rs`, `tab_context_menu.rs` | `SidebarButton`, search field, resize handle, empty state | groups 1 to 3, the split of `pane.rs` |
| Project | `project_panel/` | rows, rename field, resize handle | group 3, #215, the split of `project_panel.rs` |

### Wave 3

| Area | Files | Elements | Waits for |
| --- | --- | --- | --- |
| Editor: menus and notes | `editor/src/code_context_menus.rs`, `hover_popover.rs`, `signature_help.rs`, `element/inspection_widget.rs`, `code_lens.rs`, `inline_input.rs`, `git.rs`, `fold.rs` | rows, popover, field, links | groups 1 to 4, #215 |
| Editor: files and sides | `editor/src/element/header.rs`, `split.rs`, `split_editor_view.rs`, `text_editor_with_preview.rs` | resize handle, card | group 3, #215 |
| Agents: sidebar | `agents_window/src/sidebar.rs`, `history.rs`, `session_switcher.rs`, `inspector.rs` | rows, fields | #204, #207 |
| Agents: message field | `agents_window/src/thread_view/composer.rs`, `activity_bar.rs`, `attachments.rs`, `find.rs`, `model_picker.rs` | `RoundButton`, fields, rows | #207 |
| Agents: questions and panels | `agents_window/src/thread_view/elicitation_card.rs`, `permission_prompts.rs`, `kiro_panel.rs`, `omp_panel.rs`, `model_hub.rs`, `suggestions.rs` | radio, tabs, rows, spinner, buttons | groups 1 to 5 |
| Agents: conversation | `agents_window/src/thread_view/timeline.rs`, `steps.rs`, `tool_card.rs`, `tool_body.rs`, `child_session_view.rs` | links, disclosure, spinner | #204, #207 |
| Reading | `markdown/`, `markdown_preview/`, `media_viewer/` | copy button, empty and error state | #204, the split of `markdown.rs` |

### Last

One pull request deletes what nobody uses any more: the elements under "Going away" in `elements.md`, their pictures, `workspace/src/theme_preview.rs`, and the constants in `agents_window/src/design.rs` that `ui` has too.

## The same pictures on macOS

`crates/ui/tests/design_pictures.rs` compares the elements on Ubuntu, where the pictures in `elements/` are drawn. On macOS it is `ignore`d until its tolerance has been measured: macOS smooths letters in its own way, and no setting of the renderer changes that.

To measure it, run the test once on a Mac with `-- --ignored`. For each element that differs it prints how many pixels do, and marks them in `target/design-pictures/elements/*.diff.png`.

1. Every marked pixel has to be at the edge of a letter or an icon. If a surface, a line or a position differs, that is a bug to fix, not a tolerance.
2. The largest share of different pixels, rounded up to the next half percent, becomes the limit for macOS in `utils/design_pictures.rs`.
3. Take the `ignore` away. The test is in `[profile.macos]` of `.config/nextest.toml` already.

## Rules for the linter

`tooling/fast-lints/src/ui-source-rules.js` already finds close buttons, buttons, glass and dialogs built by hand, by searching the text of the sources. A lint in `tooling/lints` sees types instead of text, reports the place in the editor, and can carry the same exceptions as `#[expect]` with a reason. Once #203 is merged, these rules belong there, outside `ui`, `ui_input` and `gpui`:

| Rule | Finds |
| --- | --- |
| `clickable_div` | `on_click` on a `Stateful<Div>` |
| `own_radius` | `rounded*` with a number, and `rounded_sm` to `rounded_2xl` |
| `own_colour` | `rgb`, `rgba` and `hsla` with numbers |
| `own_surface` | `shadow*` and `backdrop_blur` |
| `own_spinner` | `with_rotate_animation` |
| `own_field` | `EditorElement::new` for a single-line editor |

Start each with `expect` at the places that exist, as #203 does. An area is finished when it has none left. When the last text rule has a lint, delete `ui-source-rules.js`.
