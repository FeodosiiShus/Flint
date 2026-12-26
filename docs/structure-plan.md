# План разбиения больших файлов

Снимок `main` от 26 декабря 2026 (после #191). Номера строк могли сдвинуться, ориентируйтесь на имена. Коротко: 36 PR по самым большим файлам в четырёх волнах, затем остальные; крейты не дробим, потому что измеренного выигрыша нет.

## Правила для каждого PR

1. Одна строка таблицы — одна сессия — один PR. Код только переезжает. Исправления, переименования и «заодно» — отдельным PR.
2. Число тестов до и после одинаковое. Сравнить по CI: сумма в строке `Summary` у `nextest` для этого крейта до и после переноса, и `git grep -c` по атрибутам `#[test]`, `#[gpui::test]` и им подобным. Имена функций тестов не менять.
3. Код — до 1000 строк в файле, тесты — до 1500. Функцию длиннее предела не резать в этом же PR: она переезжает целиком.
4. Модуль назван по теме (`dock_layout`, не `utils` и не `part2`). Файл лежит в папке с именем родителя: `pane.rs` → `pane/drag.rs`. Для корня крейта (`editor.rs`, `workspace.rs`, `zed`-модули из `main.rs`) — рядом с ним, в `src/`.
5. Публичный API не расширять. Дочерний модуль видит приватные поля и методы родителя; методу, который зовут из родителя или соседей, хватает `pub(super)`. Типы, которые были `pub`, родитель реэкспортирует: `pub use drag::DraggedTab;`.
6. Общие помощники тестов переезжают первыми, в `tests/support.rs`, с `pub(super)`.
7. Перед PR прочитать «Что может сломаться» ниже.
8. Атрибуты `#[expect(…)]` переезжают вместе с кодом. Если линтер пишет, что `expect` не выполнен, атрибут убрать. Число строк в `expect(file_too_long, reason = "at most N lines")` опустить до новой длины; когда файл стал короче предела, убрать атрибут. Новых `allow` и `expect` не добавлять.
9. Два PR по одному файлу не идут одновременно.
10. Старые `unwrap` помечены на функциях. Функция переезжает вместе с атрибутом, поэтому новые функции в новых и старых файлах закрыты сразу. Последний шаг крейта — `forbid` в корне, см. строку 41.

## Что может сломаться, а CI на Ubuntu не покажет

- **`crates/gpui_apple/build.rs`** читает через cbindgen ровно пять файлов: `gpui/src/{scene,geometry,color,window,platform}.rs`. Если тип, который нужен шейдерам (в `window.rs` это `ContentMask`), уедет в другой файл, сборка на Mac сломается, а на Ubuntu всё будет зелёным. Такие типы оставить на месте.
- **`[profile.macos]` в `.config/nextest.toml`**: у `worktree` и `fs` фильтры точные (`test(=test_write_file)`). Как только тест попадает в модуль, его имя становится `files::test_write_file`, и он молча перестаёт запускаться на Mac. Знак `=` заменить полным новым именем. Фильтры без `=` ищут подстроку и переживут перенос, если не менять имя функции или модуля (`background_image_pixels::`, `design_pixels::`, `tool_window_film::`).
- **`include_str!` и `include_bytes!`** считают путь от файла. Они есть в `git/src/repository.rs` (`./checkpoint.gitignore`), `zed/src/zed.rs` (иконки), `editor_tests.rs` и `agents_window/src/tests.rs`.
- **Код под `cfg(target_os = "macos")`** на Ubuntu не компилируется. Он есть в `workspace.rs`, `pane.rs`, `repository.rs`, `window.rs`, `project_panel.rs`, `zed.rs` (18 мест) и `worktree_tests.rs` (5). Импорты для него проверить глазами.
- **`script/ci-plan`** отличает тесты по `#[cfg(test)]` прямо над `mod tests;`. Если атрибут пропустить, правка теста станет перепроверять все зависимые крейты.
- **Макросы `actions!`** задают имя действия и пространство имён. Их не переносить: на имена ссылаются раскладки клавиш.

## Порядок

Сначала файлы, которые сейчас никто не правит. Внутри волны строки можно делать параллельно, кроме строк с одним и тем же файлом: они идут по порядку номеров. `agents_window` — последним.

### Волна 1. Только тесты, конфликтов нет

Самый безопасный шаг: меняются только тестовые файлы, поэтому CI перепроверяет один крейт.

| № | Крейт | Файл (строк) | На какие модули | Где тесты | Что может сломаться |
| --- | --- | --- | --- | --- | --- |
| 1 | editor | `editor_tests.rs` (50 313), первая половина | `editor_tests/`: `selection`, `folding`, `cursor_movement`, `scrolling`, `deletion`, `newline`, `indentation`, `line_operations`, `rewrap`, `clipboard`, `add_selection` (2 файла), `select_next`, `syntax_selection`, `autoindent`, `autoclose` | там же, помощники в `editor_tests/support.rs` | ~20 000 строк. Помощниками пользуются и другие файлы крейта: реэкспорт из `editor_tests.rs` |
| 2 | editor | `editor_tests.rs`, вторая половина | `snippets`, `formatting` (3 файла), `signature_help`, `completion` (4 файла), `comments`, `highlights`, `following`, `diff_hunks` (3 файла), `indent_guides`, `go_to_definition`, `folded_buffers`, `breakpoints`, `bookmarks` (2 файла), `rename`, `linked_edits`, `language_indent`, `markdown_paste`, `sticky_scroll`, `align_selections`, `soft_wrap` | там же | После строки 1. `include_str!("../../grammars/…")` получает ещё один `../` |
| 3 | project_panel | `project_panel_tests.rs` (14 625) | `project_panel_tests/`: `tree`, `editing`, `clipboard`, `undo`, `selection`, `collapse`, `drag_and_drop`, `reveal`, `deletion`, `hide_root`, `sorting`, `context_menu`, `excluded_directories`, `appearance` | там же, `support.rs` | Модуль `background_image_pixels` должен сохранить имя (фильтр macOS) |
| 4 | multi_buffer | `multi_buffer_tests.rs` (9 767) | `multi_buffer_tests/`: `editing`, `excerpts`, `diff_hunks`, `inverted_diff`, `random` (с `ReferenceMultibuffer`), `word_diff`, `anchors`, `singleton`, `two_buffers` | там же | Тесты с `ReferenceMultibuffer` держать вместе с ним |
| 5 | worktree | `worktree_tests.rs` (9 294) | `tests/integration/`: `traversal`, `symlinks`, `rescans`, `scan_settings`, `file_events`, `random_changes`, `gitignore`, `git_repositories`, `encoding`, `remote_worktree`, `scan_depth` | там же | 18 точных фильтров macOS (`=test_…`); фильтр `test_random_worktree_changes` |
| 6 | git | `repository.rs` (16 486), `mod tests` | `repository/tests/`: `commits_and_hooks`, `graph`, `checkpoints`, `worktrees`, `branches`, `remotes_and_push`, `conflicts`, `stash_and_rebase`, `diff_bases`, `parsing` | `repository/tests.rs` + папка | Помощник `configure_test_repository`; фильтр `a_file_name_in_decomposed_unicode_is_staged` |
| 7 | terminal | `terminal.rs` (8 169), `domain_tests`, `tests`, `extra_tests` | `terminal/tests/`: `agent_titles`, `processes`, `mouse_and_selection`, `output`, `hyperlinks`, `perf`, `domain`, `conversions` | `terminal/tests.rs` + папка | Фильтр `test_terminal_eof` |
| 8 | markdown | `markdown.rs` (8 342), `mod tests` | `markdown/tests/`: `code_blocks`, `images`, `tables`, `selection`, `highlights` | `markdown/tests.rs` + папка | – |
| 9 | git_ui | `git_graph.rs` (7 845), `mod tests` | `git_graph/tests/`: `lanes`, `loading`, `selection`, `persistence`, `actions` | `git_graph/tests.rs` + папка | – |
| 10 | workspace | `pane.rs` (11 730), `mod tests` | `pane/tests/`: `max_tabs`, `pinned_tabs`, `drag_tabs`, `adding_and_removing`, `closing`, `hidden_tabs`, `tab_bar`, `property_test` | `pane/tests.rs` + папка | – |
| 11 | editor | `element.rs` (14 028), `mod tests` | `element/tests/`: `gutter`, `diagnostics`, `sticky_headers`, `line_layout`, `scrollbar`, `navigation_overlay` | `element/tests.rs` + папка | Настройка повторов для `test_wrapped_invisibles_drawing` |
| 12 | zed | `zed.rs` (8 906), `mod tests` | `zed/tests/`: `opening_paths`, `windows`, `saving`, `navigation`, `keymaps`, `quitting`, `restoring`, `closing_projects` | `zed/tests.rs` + папка | 18 мест под macOS; четыре фильтра macOS (подстроки); бинарный крейт `flint` |

### Волна 2. Код файлов, которых никто не касается

| № | Крейт | Файл | На какие модули | Где тесты | Что может сломаться |
| --- | --- | --- | --- | --- | --- |
| 13 | project | `lsp_store.rs` (18 134), `LocalLspStore` | `lsp_store/local/`: `server_lifecycle`, `lsp_messages`, `formatting`, `buffer_registration`, `edits`, `file_watchers` | 13 тестов из `mod tests` → `lsp_store/tests.rs` | `super::` в 15 уже вынесенных модулях |
| 14 | project | `lsp_store.rs`, `LspStore` | `lsp_store/`: `buffer_events`, `capabilities`, `requests`, `code_actions`, `navigation`, `completions`, `pull_diagnostics`, `diagnostics`, `inlay_hint_fetching`, `progress`, `proto_handlers`, `restart`, `workspace_diagnostics`, `symbols`, `adapter_delegate` | как в 13 | После 13. `client.add_entity_message_handler(Self::handle_…)`: обработчикам нужен `pub(super)` |
| 15 | project | `git_store.rs` (15 765), `GitStore` и `BufferGitState` | `git_store/`: `diffs`, `hunk_staging`, `repositories`, `proto_handlers` (2 файла), `buffer_git_state`, `remote_updates`, `proto_conversion` | 29 тестов → `git_store/tests/`: `commit_reads`, `diff_bases`, `permalinks` | Обработчики сообщений, как в 14 |
| 16 | project | `git_store.rs`, `Repository` | `git_store/repository/`: `jobs`, `graph`, `commit_data`, `conflicts`, `staging`, `commits_and_stash`, `remotes`, `branches_and_tags`, `worktrees`, `snapshot` | как в 15 | После 15. Порядок ключей `GitJobKey` не менять |
| 17 | git | `repository.rs`, код | `repository/`: `failure`, `parsing`, `load_revisions`, `log_filter`, `real/` (`diffs`, `branches`, `worktrees`, `staging`, `remotes`, `history`, `sequencer`), `git_binary`, `askpass` | уже в 6 | После 6. `impl GitRepository for RealGitRepository` — один блок трейта, его нельзя разделить: методы трейта остаются короткими и зовут функции из модулей. Это единственная строка, где тела методов оборачиваются |
| 18 | editor | `element.rs`, код | `element/`: `mouse_listeners` (рядом с готовым `mouse`), `selections`, `gutter`, `blame`, `lines`, `blocks`, `popovers`, `diff_hunks`, `diagnostics`, `paint`, `scrollbar`, `cursor`, `line_with_invisibles`, `highlighted_range` | уже в 11 | После 11. `prepaint` — 1384 строки в одной функции: сам он больше предела, поэтому остаётся в `element.rs` до отдельного PR с разбором функции |
| 19 | multi_buffer | `multi_buffer.rs` (8 496) | в `src/`: `editing`, `diff_state`, `diff_transforms`, `snapshot/` (`text`, `summaries`, `anchors`, `excerpts`, `syntax`, `diagnostics`), `cursor`, `chunks`, `test_support` | уже в 4 | – |
| 20 | settings_ui | `page_data.rs` (9 528) | `page_data/`: по файлу на страницу — `general`, `appearance`, `keymap`, `editor`, `languages_and_tools`, `search_and_files`, `window_and_layout`, `panels`, `debugger`, `terminal`, `version_control`, `language_settings` | 5 тестов → `page_data/tests.rs` | `panels`, `appearance` и `editor` длиннее 1000 строк: их вложенные функции-разделы вынести на уровень модуля, по два файла |
| 21 | markdown | `markdown.rs`, код | в `src/`: `style`, `mouse_selection` (`selection.rs` уже есть), `element`, `element_builder`, `rendered_text`, `parsing` | уже в 8 | После 8 |
| 22 | terminal | `terminal.rs`, код | в `src/`: `builder`, `events`, `hyperlink_actions`, `input`, `mouse`, `search`, `process_title`, `init_command` | уже в 7 | После 7. Имя `hyperlinks` в крейте уже занято |
| 23 | git_ui | `git_graph.rs`, код | `git_graph/`: `lanes`, `canvas`, `table`, `commit_details`, `changed_files`, `search`, `context_menu`, `persistence` | уже в 9 | После 9. Имя таблицы и `Domain` в `persistence` не менять: это данные пользователя |
| 24 | project_panel | `project_panel.rs` (8 769) | в `src/`: `selection`, `expansion`, `editing`, `deletion`, `clipboard`, `drag_and_drop`, `visible_entries`, `entry_details`, `render_entry`, `sticky_entries`, `context_menu` | `panel_chrome_tests` → `src/panel_chrome_tests.rs` | После 3. Фильтр macOS `copy_modifier_uses_` |
| 25 | workspace | `pane.rs`, код | `pane/`: `items`, `closing`, `saving`, `tabs`, `tab_bar`, `drag_and_drop`, `hidden_tabs`, `nav_history`, `toolbar_buttons` | уже в 10 | После 10. Код под macOS |

### Волна 3. Файлы, которые сейчас правят открытые PR

| № | Крейт | Файл | Ждёт | На какие модули | Где тесты | Что может сломаться |
| --- | --- | --- | --- | --- | --- | --- |
| 26 | project | `project_tests.rs` (24 208) | #124 | `tests/integration/`: `editorconfig`, `language_servers`, `excluded_directories`, `file_watchers`, `diagnostics` (4 файла), `lsp_edits`, `completions`, `formatting`, `rename`, `saving`, `buffer_identity`, `line_endings`, `project_wide_search`, `hovers`, `code_actions`, `staging_hunks` (2 файла), `repository_status` (2 файла), `project_group_keys`, `encoding`, `linked_worktrees` | там же, `support.rs` | Имена `lsp_store`, `git_store`, `search` уже заняты |
| 27 | editor | `editor.rs` (12 833) | #112 | в `src/`: `init`, `editor_options`, `change_list`, `construction`, `highlights`, `breakpoints`, `bookmarks_ui`, `snippets`, `indentation`, `line_operations`, `text_transforms`, `rename`, `format`, `transactions`, `excerpts`, `settings_events`, `editor_snapshot`, `prompt_editor` | тестов в файле нет | Структура `Editor` (202 поля) остаётся в `editor.rs`. Сначала сверить имена с готовыми `fold.rs`, `selection.rs`, `clipboard.rs` |
| 28 | worktree | `worktree.rs` (7 977) | #112 | в `src/`: `local`, `remote`, `snapshot`, `background_scanner`, `scanner_events`, `scan_dir`, `ignore_status`, `git_repositories`, `entries`, `decoding` | 4 теста → `decoding/tests.rs` | После 5 |
| 29 | zed | `zed.rs`, код | #112 | `zed/`: `window_options`, `workspace_setup`, `panels`, `actions`, `about_window`, `keymap_loading`, `notifications`, `opening_files` | уже в 12 | После 12. `include_bytes!` для иконок; код под macOS |
| 30 | search | `project_search.rs` (10 194) | #202, #205 | `project_search/`: `search_model`, `view`, `replace`, `query`, `bar`, `reuse_results`, `register_actions` | `project_search/tests/`: `filters`, `deploying`, `history`, `replace_all`, `search_on_type`, `reuse` | `pub mod tests` используют другие файлы крейта |
| 31 | gpui | `window.rs` (10 506) | #202, #205 | `window/`: `invalidation`, `focus`, `hitbox`, `frame`, `element_state`, `draw`, `paint`, `input_dispatch`, `keystrokes`, `mouse_dispatch`, `prompts_and_bounds`, `handles`, `element_id` | `window/tests/`: `frames`, `visibility`, `underlines`, `focus`, `touch` | `ContentMask` остаётся в `window.rs` (cbindgen). От `gpui` зависят 93 крейта: каждый перенос прогоняет все тесты |
| 32 | workspace | `workspace.rs` (20 652), `mod tests` | #202, #205 | `src/workspace_tests/`: `window_title`, `closing_windows`, `autosave`, `navigation`, `docks`, `zoom`, `islands`, `tool_window_headers`, `panel_sizes`, `saving_multibuffers`, `deleted_files`, `pinned_tabs`, `project_items`, `serialization` | `src/workspace_tests.rs` + папка | Имя модуля `tests` сменится: фильтры macOS — подстроки, их это не задевает |
| 33 | workspace | `workspace.rs`, код | #202, #205 | в `src/`: `window_title`, `opening_paths`, `item_registry`, `app_state`, `dock_actions`, `saving`, `opening_items`, `pane_navigation`, `following`, `serialization`, `actions`, `rendering`, `workspace_store`, `restoring`, `window_decorations` | уже в 32 | После 32. Рядом уже есть `persistence.rs`, `dock.rs`, `pane_group.rs`: имена не должны совпасть |

### Волна 4. `agents_window`, когда закрыты PR этого крейта

| № | Файл | На какие модули | Где тесты | Что может сломаться |
| --- | --- | --- | --- | --- |
| 34 | `thread/omp/tests.rs` (10 185) | `thread/omp/tests/`: `fixtures`, `settings`, `commands`, `tools`, `subagents`, `sessions`, `terminal`, `queue_and_background`, `parsing` (2 файла) | там же | Фикстуры по относительным путям; одно имя в папке `tests/` уже занято |
| 35 | `tests.rs` (8 370) | `tests/`: `start_page`, `changes`, `model_choice`, `worktrees`, `session_layout`, `review_panel`, `keyboard`, `checkouts`, `shell` | там же | `include_str!` раскладок клавиш |
| 36 | `agents_window.rs` (7 749) | в `src/`: `start_page`, `composer_form`, `harness_probes`, `session_list`, `session_actions`, `session_lifecycle`, `checkout_state`, `saved_state`, `title_row` | тестов в файле нет | Структура `AgentsWindow` (85 полей) остаётся на месте. Прочитать `crates/agents_window/AGENTS.md` |

### Волна 5. Остальное и последний шаг

| № | Что | Как |
| --- | --- | --- |
| 37 | Остальные длинные файлы | `git grep -l 'expect(file_too_long'` даёт список. Один файл — один PR, правила те же |
| 38 | Длинные функции | `git grep 'expect(clippy::too_many_lines'`. Это уже не перенос, а разбор: отдельные PR, тест на поведение до правки |
| 39 | `Div::prepaint` в `gpui/src/elements/div.rs` | Разбить функцию и убрать `#[allow(clippy::excessive_nesting)]`. Там `allow`, потому что с макросом `stacksafe` `expect` считается невыполненным |
| 40 | `unwrap` | `git grep "expect(clippy::unwrap_used"`: около 870 функций. По крейтам, начиная с маленьких. Когда в функции чисто, линтер сам потребует убрать атрибут |
| 41 | Последний шаг каждого крейта | Как только правило выполнено во всём крейте, его `expect` убран, а в корень добавлено `#![forbid(…)]`. Так запрет растёт вместе с разбивкой. Исключения: `cli` (clap сам вставляет `allow` на все группы), `extension_api` и `extension_host` (`wit_bindgen`), `util_macros` |
| 42 | Последний шаг всего | Ни одного `expect` для этих правил не осталось. В `AGENTS.md` переходные пункты заменяются правилом ниже |

Правило для `AGENTS.md` после шага 42:

> Файл — до 1000 строк (тесты — 1500), функция — до 150, вложенность — до 10. Линтеры запускаются сами в конце хода и перед push. Игноры не ставить: `allow` и `expect` для этих правил — ошибка компиляции. Раздели код.

## Крейты: сейчас не дробить

Я измерил сборку, пересборку после правки и время тестов. Ни одно деление не окупается, поэтому в таблицах выше только модули. Замеры сделаны на Linux, 4 ядра, профиль `dev`, `cargo build -p zed --timings`.

### Сборка с нуля: 851 с

| Что собирается | Когда, с | Сколько, с |
| --- | --- | --- |
| `ffmpeg-sys-next`, скрипт сборки | 392–835 | 443 |
| `git_ui` | 583–718 | 135 |
| `agents_window` | 596–714 | 118 |
| `extension_host` | 557–645 | 88 |
| `project` | 307–368 | 61 |
| `editor` | 353–401 | 48 |
| `gpui` | 117–138 | 21 |

Последним заканчивается `ffmpeg`, приложение ждёт только его. Все остальные крейты, кроме `media_viewer`, готовы на 85 с раньше. Если разделить `git_ui` или `agents_window`, сборка с нуля короче не станет.

### Пересборка после правки одной строки

| Правка в крейте | Всего | Пересобирается крейтов | Из них сам крейт | `zed` и компоновка |
| --- | --- | --- | --- | --- |
| `git_ui` | 12,5 с | 3 | 4,5 с | 6,9 с |
| `agents_window` | 12,0 с | 3 | 3,5 с | 7,7 с |
| `project` | 20,2 с | 45 | 4,8 с | 5,1 с |
| `editor` | 26,5 с | 27 | 5,8 с | 8,5 с |
| `gpui` | 38–50 с | 91 | 5,7 с | 7,8 с |

Сам крейт занимает 4–6 с, и это предел экономии от деления. Остальное — зависящие от него крейты и компоновка. Проверка clippy после правки занимает 1–3 с.

### CI

`script/ci-plan` запускает тесты изменённого крейта и всех, кто от него зависит. Поэтому деление помогло бы, только если тяжёлые тесты относятся к одной части, а меняют чаще другую. Время тестов из полного прогона 26 декабря, в секундах одного ядра:

| Крейт | Всего | Крупнейшие части | Что дало бы деление |
| --- | --- | --- | --- |
| `zed` | 1823 | 181 тест на модуль `zed` | Ничего: тесты открывают всё приложение |
| `editor` | 1316 | `editor_tests` 435, `display_map` 155 | Ничего: тесты `display_map` нужны и при правке редактора |
| `agents_window` | 805 | `flicker_tests` 148, `thread_view` 142; `thread` 60 при 3022 тестах | Вынос `thread` (75 000 строк) убрал бы 60 с из 805, на четырёх ядрах это 15 с |
| `git_ui` | 654 | `branch_operations` 162, `merge_tool` 146, `git_log` 131 | См. ниже |

Весь прогон ждёт не эти тесты, а задание «Memory and performance»: 35 минут против 9–14 минут у заданий с тестами.

### Единственный кандидат: `git_ui::merge_tool`

- 37 700 строк, 649 тестов. При правке только в нём CI запускал бы 146 с тестов вместо 654, то есть примерно на 2 минуты меньше на четырёх ядрах. Весь прогон от этого короче не станет.
- Мешает взаимная зависимость: `merge_tool` использует `branch_operations`, `branch_refs` и `conflict_view`, а 11 файлов `git_ui` используют `merge_tool`. Сначала пришлось бы вынести общие типы.
- Вернуться к нему стоит, если «Memory and performance» станет быстрее тестов.

### Что ускорит работу вместо деления

1. **`ffmpeg`**: 443 с из 851 при сборке с нуля. Готовая библиотека или общий кэш дали бы больше, чем любое деление крейтов.
2. **«Memory and performance»**: 35 минут, определяет длину всего прогона.
3. **Тесты `zed`**: 189 тестов занимают 1823 с, почти по 10 с на тест.

Это предложения, не часть плана.

## Проверка после всех переносов

- Число тестов в крейте не изменилось, фильтры `[profile.macos]` находят те же тесты: `cargo nextest list --profile macos` на Mac до и после.
- Сборка macOS проходит после волны 2 и после каждой строки, где в последнем столбце упомянут macOS. На Ubuntu этого не видно.
