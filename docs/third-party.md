# Third-party code and icons

Flint is based on [Zed](https://github.com/zed-industries/zed), licensed under GPL-3.0-or-later with Apache-2.0 components where marked.

The licenses of Rust dependencies are collected by [`cargo-about`](https://github.com/EmbarkStudios/cargo-about) from [`script/licenses/zed-licenses.toml`](../script/licenses/zed-licenses.toml) when the app is bundled, and are included in the app. The build fails if a dependency has a license that isn't on the accepted list.

[FFmpeg](https://ffmpeg.org) is linked into the app under LGPL-2.1-or-later, without its GPL parts. The `ffmpeg-sys-next` crate downloads its source from GitHub and compiles it.

Voice input uses [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) through the `transcribe-cpp` crates, licensed under MIT, Copyright (c) 2026 The transcribe.cpp authors. It contains [ggml](https://github.com/ggml-org/ggml), MIT, Copyright (c) 2023-2026 The ggml authors; the licenses of the other code it contains, miniz and Silero VAD among it, are in [its list](https://github.com/handy-computer/transcribe.cpp/blob/main/THIRD-PARTY-LICENSES.md).

The speech model is not part of Flint. When you agree, Flint downloads [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) by NVIDIA, licensed under [CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/), as [converted to GGUF with 8-bit weights](https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf) by the authors of transcribe.cpp. The weights were not retrained.

`assets/icons/mic.svg` is the `mic` icon of [Lucide](https://lucide.dev), licensed under ISC.

These files in `crates/grammars/src` come from the grammars they highlight, all licensed under MIT:

| In Flint                                                                                                      | Source                                                  |
| ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `{awk,clojure,jq,nix,perl,rego,solidity,sql,starlark,typst}/highlights.scm` and `php/injections.scm`, changed | [arborium](https://github.com/bearcove/arborium) 2.18.2 |
| `less/highlights.scm`, changed                                                                                | The `tree-sitter-less` 1.0.0 crate                      |
| `scss/highlights.scm`, changed                                                                                | The `tree-sitter-scss` 1.0.0 crate                      |
| `svelte/highlights.scm`, changed                                                                              | The `tree-sitter-svelte-ng` 1.0.2 crate                 |
| `nginx/highlights.scm`                                                                                        | The `tree-sitter-nginx` 1.0.1 crate                     |
| `prisma/highlights.scm`                                                                                       | The `tree-sitter-prisma-io` 1.6.0 crate                 |

The font selection for text in SVG images, in `crates/gpui/src/svg_renderer.rs`, is changed from `FontdbResolver` in `crates/usvg/src/text/fontdb.rs` of [resvg](https://github.com/linebender/resvg) 0.51.0, licensed under Apache-2.0 or MIT.

The handling of Kiro in `crates/agents_window/src/thread` that makes Stop wait for the start of a turn and hides the fetch of cloud settings follows `packages/provider-kiro/src/server/adapter.ts` and `packages/provider-acp/src/server/adapter.ts` of [T3 Code](https://github.com/pingdotgg/t3code), commit `d0fb04dff072d23cc97ae5bf90d03aa2d6521cd1`. Which of Kiro's model errors means a missing login, in `crates/agents_window/src/acp.rs`, follows `src/main/acp/acp-dialects/kiro-dialect.ts` of [Orca](https://github.com/stablyai/orca), commit `2c9750169f10eba00a42a6c98fd9c1c1d2058fa6`. The recorded messages in `CLOUD_CONFIG` in `crates/agents_window/src/thread/kiro/fixtures.rs` come from `crates/cyril-core/tests/fixtures/kas/startup-cloud-config-2.21.0.jsonl` of [cyril](https://github.com/dwalleck/cyril), commit `086d51bb2f509d33a3ef7f26f7244970480c936f`. All three are licensed under MIT: Copyright (c) 2026 T3 Tools Inc., Copyright (c) 2026 Lovecast Inc., and Copyright (c) 2026 Daryl Walleck.

The checks before a worktree with submodules is deleted, in `crates/agents_window/src/worktree.rs`, follow `src/main/git/worktrees/removal/worktree-removal-preflight.ts` and `worktree-submodule-repositories.ts` of [Orca](https://github.com/stablyai/orca), commit `0e01758944468a7d8b2db96c149f6fd787579fed`, MIT, Copyright (c) 2026 Lovecast Inc.

The search of conversations in the Agents window history, in `crates/agents_window/src/history/text_search.rs`, takes from `src/main/ai-vault-search/query/session-search-engine.ts` of [Orca](https://github.com/stablyai/orca), commit `74da4904`, the idea of ranking sessions found by name apart from those found by text, with one excerpt for each. MIT, Copyright (c) 2026 Lovecast Inc.

The predictive typing engine, in `crates/predictive_text`, is ported from `crates/predict` of [oh-my-pi](https://github.com/can1357/oh-my-pi), commit `c293f2db4b0db6c43b4285ad9a708580cc01a709`, MIT, Copyright (c) 2025 Mario Zechner, Copyright (c) 2025-2026 Can Bölük, Copyright (c) 2026 Stencil Labs, Inc. The license text is in `crates/predictive_text/LICENSE-OMP`. Its `data/web-prior.bin.zst` is built from the English word counts of [Peter Norvig](https://norvig.com/ngrams/), MIT. The Ukrainian and Russian word lists beside it come from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) by Hermit Dave (`content/2018/{uk,ru}`, counted from OpenSubtitles), licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Changed: lowercased, limited to words of the language's own letters, vulgar words and rare words removed, counts rescaled and compressed; `crates/predictive_text/data/README.md` lists every change. The changed lists are under the same license.

The fast Rust structural checks in `tooling/fast-lints` follow the function-line and nesting checks in [rust-clippy](https://github.com/rust-lang/rust-clippy/tree/rust-1.101.0/clippy_lints/src), tag `rust-1.101.0`, licensed under Apache-2.0 or MIT, Copyright (c) The Rust Project Contributors.

The rest of this page lists what comes from [JetBrains/intellij-community](https://github.com/JetBrains/intellij-community), licensed under Apache-2.0. JetBrains and IntelliJ names and logos are trademarks of JetBrains s.r.o.

Which files of an answer are shown as cards, by their extension, in `crates/agents_window/src/thread/agent_file.rs` and `crates/agents_window/src/thread_view/file_cards.rs`, follows the idea of `packages/shared/src/mediaPreview.ts` of [T3 Code](https://github.com/pingdotgg/t3code), commit `142829be`. No code was copied. MIT, Copyright (c) 2026 T3 Tools Inc.

Which files of a Git directory say that the checkout, the branches or the worktrees changed, in `crates/agents_window/src/checkout_watch/git_dir_watch.rs`, follows the behavior of `plugins/git4idea/backend/src/repo/GitRepositoryUpdater.kt` and `GitRepositoryFiles.java` of IntelliJ, as of 2026-12-27. No code was copied.

## Code and colors

| In Flint                                                                                                                     | Source                                                                                                                                                                                                                                                                                                                                                                                                 | Commit or tag                              |
| ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------ |
| Commit graph: `crates/git_ui/src/git_log/graph.rs` and `crates/git_ui/src/git_log/graph/`                                    | Rust port of `platform/vcs-log/graph`, `platform/vcs-log/graph-api` and `platform/vcs-log/impl/src/com/intellij/vcs/log/{graph,paint}`                                                                                                                                                                                                                                                                 | `ace3ff1afc7b514bf4e69d9c83adc7adf736f781` |
| Show Usages popup: `crates/show_usages`                                                                                      | Rust port of `ShowUsagesAction`, `ShowUsagesTable`, `ShowUsagesTableCellRenderer` and `ShowUsagesHeader` in `platform/lang-impl/src/com/intellij/find/actions`                                                                                                                                                                                                                                         | `7abdf9b3f062d0b4fe954587e124d6d587241621` |
| Code author hint                                                                                                             | Port of `getCodeAuthorInfo` and the author texts in `platform/vcs-impl/src/com/intellij/codeInsight/hints/VcsCodeVisionProvider.kt`, and of the `label.new.code` and `label.*.author.*` strings in `VcsBundle.properties`                                                                                                                                                                              | `idea/243.22562.145`                       |
| Default colors in `theme_overrides."Eva Dark"`                                                                               | `platform/platform-resources/src/themes/islands/ManyIslandsDark.theme.json`                                                                                                                                                                                                                                                                                                                            | `0ad391f70a62eabbec6db656f473e1284e1110a9` |
| Agent notifications: `crates/agents_window/src/notifications.rs`                                                             | When to notify and withdraw, as in `apps/web/src/components/ThreadNotificationCoordinator.tsx` of [T3 Code](https://github.com/pingdotgg/t3code) and `src/main/notifications/notification-delivery-service.ts` of [Orca](https://github.com/stablyai/orca)                                                                                                                                             | `376f978`, `91d8940`                       |
| Mermaid diagrams: `crates/mermaid_render`, `crates/markdown/src/diagram.rs` and `crates/gpui/src/svg_renderer/text_width.rs` | Adapted from `crates/mermaid_render`, `crates/markdown/src/mermaid.rs` of [Zed](https://github.com/zed-industries/zed) and `crates/gpui/src/svg_renderer.rs` of [GPUI](https://github.com/zed-industries/gpui). Diagrams are laid out by the [merman](https://github.com/Latias94/merman) crate (MIT OR Apache-2.0), a Rust reimplementation of [Mermaid](https://github.com/mermaid-js/mermaid) (MIT) | `a83ce67`, `ae35287`                       |

## Icons

All icons below are in `assets/icons` and keep their JetBrains copyright header. They are unmodified copies unless the table says otherwise.

### Tool windows

Commit `0ad391f70a62eabbec6db656f473e1284e1110a9`.

| In Flint                                                 | Source                                                                          |
| -------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `tool_window_{project,vcs,search,problems,services}.svg` | `platform/icons/src/expui/toolwindows/{project,vcs,find,problems,services}.svg` |
| `tool_window_more.svg`                                   | `platform/icons/src/expui/general/moreHorizontal.svg`                           |
| `tool_window_terminal.svg`                               | `plugins/terminal/resources/icons/expui/toolwindow/terminal.svg`                |
| `{locate,expand_all,collapse_all}.svg`                   | `platform/icons/src/expui/general/{locate,expandAll,collapseAll}.svg`           |

The tool window icons are the 20×20 drawings, whose source files end in `@20x20`. The `_compact` icons are the 16×16 drawings, from the files without that ending.

### Git Branches popup

Commit `0ad391f70a62eabbec6db656f473e1284e1110a9`.

| In Flint                                                             | Source                                                                                                          |
| -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `fetch.svg`                                                          | `platform/icons/src/expui/vcs/fetch.svg`                                                                        |
| `{current_branch_label,current_branch_favorite_label,tag_label}.svg` | `platform/dvcs-impl/shared/resources/icons/new/{currentBranchLabel,currentBranchFavoriteLabel,branchLabel}.svg` |
| `branch_node.svg`                                                    | `platform/icons/src/vcs/branchNode.svg`                                                                         |
| `{incoming_commits,outgoing_commits}.svg`                            | `platform/dvcs-impl/shared/resources/icons/new/{incomingUpdate,outgoingPush}.svg`                               |
| `favorite_outline.svg`                                               | `platform/icons/src/nodes/notFavoriteOnHover.svg`                                                               |
| `menu_arrow.svg`                                                     | `platform/icons/src/icons/ide/menuArrow.svg`                                                                    |

### Inspection widget and Markdown preview

Commit `ace3ff1afc7b514bf4e69d9c83adc7adf736f781`.

| In Flint                                                                                                  | Source                                                                                                                                          |
| --------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `{inspections_ok,inspections_ok_empty,inspections_error,inspections_error_empty,inspections_warning}.svg` | `platform/icons/src/expui/general/inspections/{inspectionsOK,inspectionsOKEmpty,inspectionsError,inspectionsErrorEmpty,inspectionsWarning}.svg` |
| `{find_and_show_prev_matches,find_and_show_next_matches}.svg`                                             | `platform/icons/src/expui/general/{chevronUp,chevronDown}.svg`                                                                                  |
| `{layout_editor_only,layout_editor_preview,editor_preview_vertical,layout_preview_only}.svg`              | `platform/icons/src/expui/general/{editorOnly,editorPreview,editorPreviewVertical,previewOnly}.svg`                                             |

### Git tool window

Commit `ace3ff1afc7b514bf4e69d9c83adc7adf736f781`.

| In Flint                                                                             | Source                                                                                                    |
| ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| `{arrow_collapse,arrow_expand,chevron_down_large}.svg`                               | `platform/icons/src/expui/general/{chevronLeft,chevronRight,chevronDownLarge}.svg`                        |
| `cherry_pick.svg`                                                                    | `platform/dvcs-impl/shared/resources/icons/new/cherryPick.svg`                                            |
| `{close_small,close_small_hovered}.svg`                                              | `platform/icons/src/expui/general/{closeSmall,closeSmallHovered_dark}.svg`                                |
| `general_{add,delete,history,open_new_tab,refresh,scroll_down,search,soft_wrap}.svg` | `platform/icons/src/expui/general/{add,delete,history,openNewTab,refresh,scrollDown,search,softWrap}.svg` |
| `{inline_match_case,inline_regex}.svg`                                               | `platform/icons/src/expui/inline/{matchCase,regex}.svg`                                                   |
| `intelli_sort.svg`                                                                   | `platform/vcs-log/impl/resources/icons/new/intelliSort.svg`                                               |
| `{nodes_folder,nodes_star}.svg`                                                      | `platform/icons/src/expui/nodes/{folder,star}.svg`                                                        |
| `{vcs_changes,vcs_update}.svg`                                                       | `platform/icons/src/expui/vcs/{changes,update}.svg`                                                       |

### Show Usages popup

Commit `7abdf9b3f062d0b4fe954587e124d6d587241621`.

| In Flint                                                                          | Source                                                                           |
| --------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| `usages_import_statements.svg`                                                    | `platform/icons/src/expui/actions/showImportStatements.svg`                      |
| `usages_comments.svg`                                                             | `platform/icons/src/expui/codeInsight/inlayRenameInComments.svg`                 |
| `{usages_show_options,usages_preview,usages_open_in_find_window}.svg`             | `platform/icons/src/expui/general/{show,previewVertically,openInToolWindow}.svg` |
| `{usages_read_access,usages_write_access}.svg` and their `_accent` twins, changed | `platform/icons/src/expui/actions/{showReadAccess,showWriteAccess}.svg`          |
| `{usage_read_access,usage_write_access}.svg` and their `_accent` twins, changed   | `platform/icons/src/expui/gutter/{readAccess,writeAccess}.svg`                   |

Flint tints an icon with a single color, so each changed icon is split into its grey shape and its colored shape. The shapes are the same.

### Code author hint

Tag `idea/243.22562.145`. `vcs_author.svg` is the outline layer of `platform/icons/src/expui/general/user.svg`, without the fill layer.

### Kiro

`ai_kiro.svg` is the ghost of the [Kiro logo](https://kiro.dev/icon.svg) without its purple background, drawn in one color with the eyes cut out. The logo is a trademark of Amazon.

### omp

`ai_omp.svg` is the π mark of `https://omp.sh/favicon.svg` from [oh-my-pi](https://github.com/can1357/oh-my-pi), drawn in one color and resized to 16×16. MIT, Copyright (c) 2025 Mario Zechner, Copyright (c) 2025-2026 Can Bölük, Copyright (c) 2026 Stencil Labs, Inc.

### Other icons

These also carry the JetBrains copyright header, but their source files and commits weren't recorded when they were added:

- `arrow_down`, `arrow_left`, `arrow_right`, `arrow_up`, `arrow_up_right`, `case_sensitive`, `check`, `chevron_down`, `chevron_down_up`, `chevron_left`, `chevron_right`, `chevron_up`, `chevron_up_down`, `close`, `copy`, `ellipsis`, `ellipsis_vertical`, `file_icons/chevron_down`, `file_icons/chevron_right`, `file_icons/folder`, `file_icons/folder_open`, `file_lock`, `folder`, `folder_open`, `general_hide`, `git_branch`, `gutter_fold`, `gutter_fold_bottom`, `gutter_unfold`, `gutter_unfold_mirrored`, `info`, `magnifying_glass`, `menu`, `pin`, `plus`, `regex`, `settings`, `trash`, `warning`, `whole_word`, `x_circle` in `assets/icons`
- all SVG files in `assets/images/file_icons`, except `css`, `docker`, `editorconfig`, `env`, `gitignore`, `javascript`, `text`, `typescript` and `yaml` and `typescript_test` (and their `_dark` twins) and `json_dark`, which are Flint's own
