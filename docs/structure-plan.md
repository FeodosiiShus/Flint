# Splitting the large files

Lines were counted on `main` on 26 December 2026 and may have moved, so go by names. In short: PR 0 makes the moves safe, 36 pull requests split the 25 largest files, and then the other long files follow in the order in which the design system needs them. Crates are not split, because measurements show no gain.

This plan is temporary. The last step deletes it.

## Rules for each pull request

1. One row is one session and one pull request. Code only moves. Fixes, new names and other improvements go into pull requests of their own.
2. The number of tests stays the same. Compare the `Summary` line of `nextest` for the crate before and after, and count the test attributes. Test functions keep their names.
3. A file has at most 1000 lines, a file of tests 1500. A function that is too long moves as a whole and is split later.
4. A module is named after its topic (`dock_layout`, not `utils` or `part2`). Its file is in a folder named after the parent: `pane.rs` → `pane/drag.rs`. For the main file of a crate (`editor.rs`, `workspace.rs`) it is beside it in `src/`.
5. The public API doesn't grow. A child module sees the private fields and methods of its parent. A method that the parent or a sibling calls needs only `pub(super)`. The parent re-exports types that were `pub`: `pub use drag::DraggedTab;`.
6. Shared test helpers move first, to `tests/support.rs`, with `pub(super)`.
7. Read "What can break" below before you start.
8. Every `#[expect(…)]` moves with its code. When the linter says that one is unfulfilled or not needed, remove it. Lower the number in `expect(file_too_long, reason = "at most N lines")` to the new length. Add no new `allow` or `expect`.
9. Two pull requests never work on the same file at the same time.
10. Where a design area (`crates/ui/design/refactoring.md`, #219) changes the same file, the file is split first and the area follows.

## What can break without a failure on Ubuntu

- **Shaders.** `crates/gpui_apple/build.rs` reads exactly five files with cbindgen: `gpui/src/{scene,geometry,color,window,platform}.rs`. If a type that the shaders need moves to another file (in `window.rs` that is `ContentMask`), only the macOS build fails. PR 0 adds a test for this.
- **Tests that need macOS.** `[profile.macos]` in `.config/nextest.toml` has exact filters for `worktree` and `fs`, such as `test(=test_write_file)`. In a module the test is called `files::test_write_file` and would silently not run on the Mac any more. PR 0 changes these filters. The other filters look for a part of the name, so functions and the modules `background_image_pixels`, `design_pixels` and `tool_window_film` have to keep their names.
- **Relative paths.** `include_str!` and `include_bytes!` start at the file. They are in `git/src/repository.rs` (`./checkpoint.gitignore`), `zed/src/zed.rs` (icons), `editor_tests.rs` and `agents_window/src/tests.rs`.
- **Code for macOS.** Code under `cfg(target_os = "macos")` isn't compiled on Ubuntu. It is in `workspace.rs`, `pane.rs`, `repository.rs`, `window.rs`, `project_panel.rs`, `zed.rs` (18 places) and `worktree_tests.rs` (5). Check its imports by eye.
- **What CI tests.** `script/ci-plan` recognizes test files by `#[cfg(test)]` directly above `mod tests;`. Without the attribute, every change to a test also tests all crates that depend on this one.
- **Actions.** The macro `actions!` sets the name and namespace of an action, and keymaps refer to them. Leave these calls where they are.

## PR 0, before wave 1

1. In `.config/nextest.toml`, replace every `test(=name)` of `worktree` and `fs` with `test(/(^|::)name$/)`, which also finds the test in a module.
2. Move the lists of shader types and source files from `crates/gpui_apple/build.rs` to a file that `build.rs` and a new test share. The test runs on Ubuntu, runs cbindgen and checks that each type is in the header. `script/ci-plan` has to count the five files of `gpui` as input of `gpui_apple`.

## Order

Rows of a wave can run at the same time, except rows for the same file, which go in the order of their numbers. `agents_window` comes last.

### Wave 1: only tests

The safest step: only test files change, so CI tests a single crate.

| No. | Crate | File (lines) | Modules | Tests | What can break | Waits for |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | editor | `editor_tests.rs` (50,383), first half | `editor_tests/`: `selection`, `folding`, `cursor_movement`, `scrolling`, `deletion`, `newline`, `indentation`, `line_operations`, `rewrap`, `clipboard`, `add_selection` (2 files), `select_next`, `syntax_selection`, `autoindent`, `autoclose` | there, helpers in `editor_tests/support.rs` | About 20,000 lines. Other files of the crate use the helpers: re-export them from `editor_tests.rs` | – |
| 2 | editor | `editor_tests.rs`, second half | `snippets`, `formatting` (3 files), `signature_help`, `completion` (4 files), `comments`, `highlights`, `following`, `diff_hunks` (3 files), `indent_guides`, `go_to_definition`, `folded_buffers`, `breakpoints`, `bookmarks` (2 files), `rename`, `linked_edits`, `language_indent`, `markdown_paste`, `sticky_scroll`, `align_selections`, `soft_wrap` | there | `include_str!("../../grammars/…")` needs one more `../` | 1 |
| 3 | project_panel | `project_panel_tests.rs` (14,644) | `project_panel_tests/`: `tree`, `editing`, `clipboard`, `undo`, `selection`, `collapse`, `drag_and_drop`, `reveal`, `deletion`, `hide_root`, `sorting`, `context_menu`, `excluded_directories`, `appearance` | there, `support.rs` | The module `background_image_pixels` keeps its name (macOS filter) | #215 |
| 4 | multi_buffer | `multi_buffer_tests.rs` (9,780) | `multi_buffer_tests/`: `editing`, `excerpts`, `diff_hunks`, `inverted_diff`, `random` (with `ReferenceMultibuffer`), `word_diff`, `anchors`, `singleton`, `two_buffers` | there | Tests that use `ReferenceMultibuffer` stay with it | – |
| 5 | worktree | `worktree_tests.rs` (9,311) | `tests/integration/`: `traversal`, `symlinks`, `rescans`, `scan_settings`, `file_events`, `random_changes`, `gitignore`, `git_repositories`, `encoding`, `remote_worktree`, `scan_depth` | there | 18 macOS filters (PR 0); the retry rule for `test_random_worktree_changes` | PR 0, #217 |
| 6 | git | `repository.rs` (16,492), `mod tests` | `repository/tests/`: `commits_and_hooks`, `graph`, `checkpoints`, `worktrees`, `branches`, `remotes_and_push`, `conflicts`, `stash_and_rebase`, `diff_bases`, `parsing` | `repository/tests.rs` and its folder | The helper `configure_test_repository`; the filter `a_file_name_in_decomposed_unicode_is_staged` | #213 |
| 7 | terminal | `terminal.rs` (8,175), `domain_tests`, `tests`, `extra_tests` | `terminal/tests/`: `agent_titles`, `processes`, `mouse_and_selection`, `output`, `hyperlinks`, `perf`, `domain`, `conversions` | `terminal/tests.rs` and its folder | The filter `test_terminal_eof` | – |
| 8 | markdown | `markdown.rs` (8,363), `mod tests` | `markdown/tests/`: `code_blocks`, `images`, `tables`, `selection`, `highlights` | `markdown/tests.rs` and its folder | – | – |
| 9 | git_ui | `git_graph.rs` (7,852), `mod tests` | `git_graph/tests/`: `lanes`, `loading`, `selection`, `persistence`, `actions` | `git_graph/tests.rs` and its folder | – | – |
| 10 | workspace | `pane.rs` (11,738), `mod tests` | `pane/tests/`: `max_tabs`, `pinned_tabs`, `drag_tabs`, `adding_and_removing`, `closing`, `hidden_tabs`, `tab_bar`, `property_test` | `pane/tests.rs` and its folder | – | – |
| 11 | editor | `element.rs` (14,052), `mod tests` | `element/tests/`: `gutter`, `diagnostics`, `sticky_headers`, `line_layout`, `scrollbar`, `navigation_overlay` | `element/tests.rs` and its folder | The retry rule for `test_wrapped_invisibles_drawing` | – |
| 12 | zed | `zed.rs` (8,963), `mod tests` | `zed/tests/`: `opening_paths`, `windows`, `saving`, `navigation`, `keymaps`, `quitting`, `restoring`, `closing_projects` | `zed/tests.rs` and its folder | 18 places for macOS; four macOS filters; the crate is the program `flint` | – |

### Wave 2: code

| No. | Crate | File | Modules | Tests | What can break | Waits for |
| --- | --- | --- | --- | --- | --- | --- |
| 13 | project | `lsp_store.rs` (18,183), `LocalLspStore` | `lsp_store/local/`: `server_lifecycle`, `lsp_messages`, `formatting`, `buffer_registration`, `edits`, `file_watchers` | 13 tests of `mod tests` → `lsp_store/tests.rs` | `super::` in the 15 modules that exist | – |
| 14 | project | `lsp_store.rs`, `LspStore` | `lsp_store/`: `buffer_events`, `capabilities`, `requests`, `code_actions`, `navigation`, `completions`, `pull_diagnostics`, `diagnostics`, `inlay_hint_fetching`, `progress`, `proto_handlers`, `restart`, `workspace_diagnostics`, `symbols`, `adapter_delegate` | as in 13 | Message handlers (`Self::handle_…`) need `pub(super)` | 13 |
| 15 | project | `git_store.rs` (15,777), `GitStore` and `BufferGitState` | `git_store/`: `diffs`, `hunk_staging`, `repositories`, `proto_handlers` (2 files), `buffer_git_state`, `remote_updates`, `proto_conversion` | 29 tests → `git_store/tests/`: `commit_reads`, `diff_bases`, `permalinks` | Message handlers, as in 14 | – |
| 16 | project | `git_store.rs`, `Repository` | `git_store/repository/`: `jobs`, `graph`, `commit_data`, `conflicts`, `staging`, `commits_and_stash`, `remotes`, `branches_and_tags`, `worktrees`, `snapshot` | as in 15 | Keep the order of the keys in `GitJobKey` | 15 |
| 17 | git | `repository.rs`, code | `repository/`: `failure`, `parsing`, `load_revisions`, `log_filter`, `real/` (`diffs`, `branches`, `worktrees`, `staging`, `remotes`, `history`, `sequencer`), `git_binary`, `askpass` | done in 6 | `impl GitRepository for RealGitRepository` is one block and can't be divided. Its methods become short and call functions in the modules. This is the only row that wraps bodies of methods | 6, #213 |
| 18 | editor | `element.rs`, code | `element/`: `mouse_listeners` (beside the existing `mouse`), `selections`, `gutter`, `blame`, `lines`, `blocks`, `popovers`, `diff_hunks`, `diagnostics`, `paint`, `scrollbar`, `cursor`, `line_with_invisibles`, `highlighted_range` | done in 11 | `prepaint` alone has 1384 lines, so it stays in `element.rs` until it is split | 11, #215 |
| 19 | multi_buffer | `multi_buffer.rs` (8,514) | in `src/`: `editing`, `diff_state`, `diff_transforms`, `snapshot/` (`text`, `summaries`, `anchors`, `excerpts`, `syntax`, `diagnostics`), `cursor`, `chunks`, `test_support` | done in 4 | – | – |
| 20 | settings_ui | `page_data.rs` (9,560) | `page_data/`, one file for each page: `general`, `appearance`, `keymap`, `editor`, `languages_and_tools`, `search_and_files`, `window_and_layout`, `panels`, `debugger`, `terminal`, `version_control`, `language_settings` | 5 tests → `page_data/tests.rs` | `panels`, `appearance` and `editor` are over 1000 lines: move their nested functions to the level of the module, in two files each | #216 |
| 21 | markdown | `markdown.rs`, code | in `src/`: `style`, `mouse_selection` (`selection.rs` exists), `element`, `element_builder`, `rendered_text`, `parsing` | done in 8 | – | 8 |
| 22 | terminal | `terminal.rs`, code | in `src/`: `builder`, `events`, `hyperlink_actions`, `input`, `mouse`, `search`, `process_title`, `init_command` | done in 7 | The crate already has a module `hyperlinks` | 7 |
| 23 | git_ui | `git_graph.rs`, code | `git_graph/`: `lanes`, `canvas`, `table`, `commit_details`, `changed_files`, `search`, `context_menu`, `persistence` | done in 9 | Keep the name of the table and `Domain` in `persistence`: they are data of the user | 9 |
| 24 | project_panel | `project_panel.rs` (8,784) | in `src/`: `selection`, `expansion`, `editing`, `deletion`, `clipboard`, `drag_and_drop`, `visible_entries`, `entry_details`, `render_entry`, `sticky_entries`, `context_menu` | `panel_chrome_tests` → `src/panel_chrome_tests.rs` | The macOS filter `copy_modifier_uses_` | 3, #215 |
| 25 | workspace | `pane.rs`, code | `pane/`: `items`, `closing`, `saving`, `tabs`, `tab_bar`, `drag_and_drop`, `hidden_tabs`, `nav_history`, `toolbar_buttons` | done in 10 | Code for macOS | 10 |

### Wave 3: files that many changes touch

| No. | Crate | File | Modules | Tests | What can break | Waits for |
| --- | --- | --- | --- | --- | --- | --- |
| 26 | project | `project_tests.rs` (24,398) | `tests/integration/`: `editorconfig`, `language_servers`, `excluded_directories`, `file_watchers`, `diagnostics` (4 files), `lsp_edits`, `completions`, `formatting`, `rename`, `saving`, `buffer_identity`, `line_endings`, `project_wide_search`, `hovers`, `code_actions`, `staging_hunks` (2 files), `repository_status` (2 files), `project_group_keys`, `encoding`, `linked_worktrees` | there, `support.rs` | The names `lsp_store`, `git_store` and `search` are taken | #124 |
| 27 | editor | `editor.rs` (12,854) | in `src/`: `init`, `editor_options`, `change_list`, `construction`, `highlights`, `breakpoints`, `bookmarks_ui`, `snippets`, `indentation`, `line_operations`, `text_transforms`, `rename`, `format`, `transactions`, `excerpts`, `settings_events`, `editor_snapshot`, `prompt_editor` | none in this file | The struct `Editor` (202 fields) stays in `editor.rs`. Compare the names with the existing `fold.rs`, `selection.rs` and `clipboard.rs` first | – |
| 28 | worktree | `worktree.rs` (8,036) | in `src/`: `local`, `remote`, `snapshot`, `background_scanner`, `scanner_events`, `scan_dir`, `ignore_status`, `git_repositories`, `entries`, `decoding` | 4 tests → `decoding/tests.rs` | – | 5, #217 |
| 29 | zed | `zed.rs`, code | `zed/`: `window_options`, `workspace_setup`, `panels`, `actions`, `about_window`, `keymap_loading`, `notifications`, `opening_files` | done in 12 | `include_bytes!` of the icons; code for macOS | 12 |
| 30 | search | `project_search.rs` (10,217) | `project_search/`: `search_model`, `view`, `replace`, `query`, `bar`, `reuse_results`, `register_actions` | `project_search/tests/`: `filters`, `deploying`, `history`, `replace_all`, `search_on_type`, `reuse` | Other files of the crate use `pub mod tests` | – |
| 31 | gpui | `window.rs` (10,546) | `window/`: `invalidation`, `focus`, `hitbox`, `frame`, `element_state`, `draw`, `paint`, `input_dispatch`, `keystrokes`, `mouse_dispatch`, `prompts_and_bounds`, `handles`, `element_id` | `window/tests/`: `frames`, `visibility`, `underlines`, `focus`, `touch` | `ContentMask` stays in `window.rs` (shaders). 93 crates depend on `gpui`, so CI runs all tests | PR 0, #215 |
| 32 | workspace | `workspace.rs` (20,908), `mod tests` | `src/workspace_tests/`: `window_title`, `closing_windows`, `autosave`, `navigation`, `docks`, `zoom`, `islands`, `tool_window_headers`, `panel_sizes`, `saving_multibuffers`, `deleted_files`, `pinned_tabs`, `project_items`, `serialization` | `src/workspace_tests.rs` and its folder | The macOS filters look for a part of the name and still match | – |
| 33 | workspace | `workspace.rs`, code | in `src/`: `window_title`, `opening_paths`, `item_registry`, `app_state`, `dock_actions`, `saving`, `opening_items`, `pane_navigation`, `following`, `serialization`, `actions`, `rendering`, `workspace_store`, `restoring`, `window_decorations` | done in 32 | `persistence.rs`, `dock.rs` and `pane_group.rs` exist: don't reuse their names | 32, #210 |

### Wave 4: `agents_window`, once #204 and #207 are merged

| No. | File | Modules | Tests | What can break |
| --- | --- | --- | --- | --- |
| 34 | `thread/omp/tests.rs` (10,189) | `thread/omp/tests/`: `fixtures`, `settings`, `commands`, `tools`, `subagents`, `sessions`, `terminal`, `queue_and_background`, `parsing` (2 files) | there | Fixtures with relative paths. The folder already has `deep_omp_regression.rs` |
| 35 | `tests.rs` (8,375) | `tests/`: `start_page`, `changes`, `model_choice`, `worktrees`, `session_layout`, `review_panel`, `keyboard`, `checkouts`, `shell` | there | `include_str!` of the keymaps |
| 36 | `agents_window.rs` (7,764) | in `src/`: `start_page`, `composer_form`, `harness_probes`, `session_list`, `session_actions`, `session_lifecycle`, `checkout_state`, `saved_state`, `title_row` | none in this file | The struct `AgentsWindow` (85 fields) stays. Read `crates/agents_window/AGENTS.md` first |

### Row 37: the other long files

They don't wait for waves 1 to 4. A design area starts when its row here is merged, so take the rows in this order. One row is one pull request; where it says "2 PRs", divide it by folder. The rules are the same, and the pull request lists the modules it chose.

| No. | Files (lines) | Holds the design area |
| --- | --- | --- |
| 37.1 | `git_ui/src/branch_operations/`: `operation_tests` (2,574), `scenario_tests` (2,565), `integrate` (2,355), `checkout` (1,846), `manage` (1,451), `push_dialog` (1,369) | Git dialogs |
| 37.2 | `git_ui_core/src/`, 2 PRs: `worktree_dialog` (6,725) with `worktree_dialog_tests` (2,383) and `worktree_dialog_target_tests` (2,378); `worktree_picker` (3,395), `worktree_service` (2,904), `worktree_service_tests` (1,691) | Git dialogs |
| 37.3 | `git_ui/src/merge_tool/`: `conflict_resolution/tests` (2,943), `scenario_tests` (2,046), `conflicts_dialog/state` (1,820), `conflicts_dialog/flows` (1,655) | Merge conflicts |
| 37.4 | `keymap_editor/src/`: `keymap_editor` (4,574), `ui_components/keystroke_input` (1,621) | Keys |
| 37.5 | `file_finder_tests` (6,636), `file_finder` (2,295) | Pickers |
| 37.6 | `recent_projects` (2,503), `picker` (2,250), `command_palette` (1,863), `outline` (1,236), `open_path_prompt` (1,188) | Pickers |
| 37.7 | `show_usages/src/`: `popup` (2,109), `show_usages_tests` (1,888), `model` (1,626), `show_usages` (1,245); `lsp_locations` (1,589); `search_everywhere/src/delegate` (1,524) | Usages |
| 37.8 | `diagnostics/src/`: `diagnostics_tests` (2,564), `diagnostics` (1,155), `buffer_diagnostics` (1,046); `language_tools/src/`: `lsp_log_view` (1,510), `lsp_button` (1,164) | Problems and language services |
| 37.9 | `terminal_view/src/`: `terminal_view` (4,910), `terminal_panel` (3,563), `terminal_element` (3,044), `terminal_path_like_target` (1,017) | Terminal |
| 37.10 | `workspace/src/notifications` (1,765) | Start page and notifications |
| 37.11 | `git_ui/src/`: `git_panel` (5,278), `git_panel/workflow_tests` (2,188) | Changes and commit, after #211 and #213 |
| 37.12 | `git_ui/src/`: `branch_picker` (3,501), `stash_picker` (1,103), `ref_matcher` (1,103), `branches_popup/`: `tests` (4,153), `tree` (2,510), `delegate` (2,288), `tree/deep_tests` (1,943), `ref_menu` (1,601), `rows` (1,300) | Branches, after #213 |
| 37.13 | `git_ui/src/git_log/`: `commit_table` (2,638), `branches_pane` (2,378), `scenario_tests` (2,291), `filter_toolbar` (2,188), `commit_table/operations` (1,762), `changes_browser` (1,711), `ref_labels` (1,447), `changes_browser/model` (1,226), `log_tab` (1,080), `graph/linear_graph` (1,077) | Git log |
| 37.14 | `git_ui/src/git_ui` (1,565) | Git graph, with rows 9 and 23 |
| 37.15 | `git_ui/src/`: `project_diff` (2,485), `commit_view` (1,771), `branch_diff` (1,199), `solo_diff_view` (1,080), `diff_multibuffer` (1,076), `staged_diff` (1,005) | Comparisons |
| 37.16 | `settings_ui/src/settings_ui` (6,010) | Settings, after #216 |
| 37.17 | `search/src/`: `buffer_search` (4,952), `text_finder/delegate` (1,645) | Search, with row 30 |
| 37.18 | `title_bar` (4,094) | Title row |
| 37.19 | `workspace/src/`: `dock` (2,096), `dock_tests` (1,627), `pane_group` (1,476), `tab_context_menu` (1,312) | Panes and sides, with rows 10 and 25 |
| 37.20 | `project_panel/src/`: `project_panel_extra_tests` (2,815), `project_panel_layout_tests` (1,614), `undo` (1,039) | Project, with rows 3 and 24 |
| 37.21 | `editor/src/`: `hover_popover` (3,747), `code_lens` (3,467), `code_context_menus` (2,157), `git` (1,949), `fold` (1,355), `element/inspection_widget` (1,330) | Editor: menus and notes, after #215 |
| 37.22 | `editor/src/`: `split` (6,523), `element/header` (1,153), `text_editor_with_preview` (1,107) | Editor: files and sides, after #215 |
| 37.23 | `agents_window/src/`: `inspector/tests` (2,586), `inspector` (2,309), `sidebar` (1,863), `sidebar/tests` (1,774) | Agents: sidebar, after #204 and #207 |
| 37.24 | `agents_window/src/thread_view/`: `composer_tests/controls_tests` (6,375), `composer_tests` (3,472), `composer` (2,505), `composer_tests/view_tests` (2,277), `model_picker` (1,559), `activity_bar` (1,131), `attachments` (1,052) | Agents: message field, after #207 |
| 37.25 | `agents_window/src/thread_view/`: `kiro_panel` (1,535), `elicitation_card` (1,366), `model_hub` (1,141), `session_controls` (1,021) | Agents: questions and panels |
| 37.26 | `agents_window/src/thread_view/`: `timeline` (2,433), `child_session_view` (1,780); `thread_view` (1,193) | Agents: conversation, after #204 and #207 |
| 37.27 | `markdown/src/`: `deep_tests` (3,065), `parser` (1,896), `html/html_parser` (1,014); `markdown_preview_view` (1,851); `media_viewer/src/ffmpeg_player` (1,138) | Reading, with rows 8 and 21 |

The areas "Extensions" and "Windows of the app itself" have no long files and wait for nothing here.

The files that no design area changes come last, one pull request for each line at most:

- `agents_window`: `thread` and the files in `thread/`, `saved_sessions_tests`, `usage`, `worktree` and the other tests
- `editor`: `inlays/`, `display_map/`, `hover_links`, `items`, `input`, `semantic_tokens`, `columnar_selection`, `selection`, `navigation` and the rest
- `gpui`: `elements/div`, `geometry`, `platform`, `app`, `profiler/`, `elements/list` and the rest. `geometry`, `platform`, `scene` and `color` are read for the shaders, see PR 0
- `project`: `lsp_command`, `project`, the integration tests and the rest
- `workspace`: `persistence`, `multi_workspace`, `multi_workspace_tests`, `item`, `background_image`
- `ui`: `context_menu`, `scrollbar`, `data_table`, `thread_item`, `toggle` and the rest, in agreement with the design system, which changes these elements first
- `language`, `languages`, `settings`, `settings_content`, `theme`, `theme_settings`, `fs`, `util`, `git`, `text`, `rope`, `buffer_diff`, `migrator` and every other crate that `git grep -l 'expect(file_too_long' -- crates` still finds

### Last steps

| No. | What | How |
| --- | --- | --- |
| 38 | Long functions | `git grep 'expect(clippy::too_many_lines'`. This is no move: one pull request each, with a test of the behavior first |
| 39 | `Div::prepaint` in `gpui/src/elements/div.rs` | Split the function and remove its `#[allow(clippy::excessive_nesting)]`. It has an `allow` because `expect` is always reported as unfulfilled beside the macro `stacksafe` |
| 40 | `unwrap` | `git grep "expect(clippy::unwrap_used"` finds about 870 functions. Go crate by crate and start with small ones |
| 41 | Last step of each crate | As soon as a whole crate keeps a rule, add it to `#![forbid(…)]` at the root of the crate. Exceptions: `cli` and `zed` (clap sets `allow` for whole groups), `extension_api` and `extension_host` (`wit_bindgen`), `util_macros` |
| 42 | Last step of all | No `expect` for these rules is left. Replace "Limits for code" in `AGENTS.md` with the rule below, and delete this file |

> A file has at most 1000 lines (1500 with tests), a function 150, and blocks are nested at most 10 deep. The linters run by themselves at the end of a turn and before a push. Never ignore them: `allow` and `expect` for these rules don't compile. Split the code.

## Why no crate is split

Measured on Linux with 4 cores and the `dev` profile, with `cargo build -p zed --timings`.

### Build from scratch: 851 s

| What is built | When, in s | How long, in s |
| --- | --- | --- |
| `ffmpeg-sys-next`, build script | 392–835 | 443 |
| `git_ui` | 583–718 | 135 |
| `agents_window` | 596–714 | 118 |
| `extension_host` | 557–645 | 88 |
| `project` | 307–368 | 61 |
| `editor` | 353–401 | 48 |
| `gpui` | 117–138 | 21 |

`ffmpeg` ends last, and the app waits only for it. All other crates except `media_viewer` are ready 85 s earlier. Splitting `git_ui` or `agents_window` wouldn't make this build shorter.

### Build after changing one line

| Changed crate | Total | Crates built again | The crate itself | `zed` and linking |
| --- | --- | --- | --- | --- |
| `git_ui` | 12.5 s | 3 | 4.5 s | 6.9 s |
| `agents_window` | 12.0 s | 3 | 3.5 s | 7.7 s |
| `project` | 20–25 s | 45 | 4.8 s | 5.1 s |
| `editor` | 26 s | 27 | 5.8 s | 8.5 s |
| `gpui` | 38–50 s | 91 | 5.7 s | 7.8 s |

The crate itself takes 4 to 6 s, which is the most that splitting it could save. The rest are the crates that depend on it, and linking.

### CI

`script/ci-plan` tests the changed crate and all that depend on it. So a split only helps if the slow tests belong to one part and most changes to another. Seconds of tests in the full run of 26 December, on one core:

| Crate | Total | Largest parts | What a split would give |
| --- | --- | --- | --- |
| `zed` | 1,823 | 181 tests in the module `zed` | Nothing: the tests open the whole app |
| `editor` | 1,316 | `editor_tests` 435, `display_map` 155 | Nothing: a change to the editor needs the tests of `display_map` too |
| `agents_window` | 805 | `flicker_tests` 148, `thread_view` 142, `thread` 60 | Without `thread` (75,000 lines) 60 s less, or 15 s on four cores |
| `git_ui` | 654 | `branch_operations` 162, `merge_tool` 146, `git_log` 131 | See below |

A run doesn't wait for these tests but for "Memory and performance", which takes 35 minutes, compared with 9 to 14 minutes for the jobs with tests.

### The only candidate: `git_ui::merge_tool`

It has 37,700 lines and 649 tests. A change only there would run 146 s of tests instead of 654, about 2 minutes less on four cores, but the whole run wouldn't get shorter. `merge_tool` also uses `branch_operations`, `branch_refs` and `conflict_view`, while 11 files of `git_ui` use `merge_tool`, so shared types would have to move out first. Look at it again when "Memory and performance" is faster than the tests.

### What would save more time

1. `ffmpeg` takes 443 of the 851 s of a build from scratch. A ready library or a shared cache would save more than any split.
2. "Memory and performance" decides how long a run of CI takes.
3. The 189 tests of `zed` take 1,823 s, almost 10 s each.

These are suggestions and not part of the plan.

## Check on a Mac

The macOS build has to pass after wave 2, and after each row that mentions macOS or the shaders. `cargo nextest list --profile macos` has to find the same tests before and after.
