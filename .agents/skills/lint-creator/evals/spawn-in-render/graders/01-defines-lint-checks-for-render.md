---
type: llm
focus: { source: file, path: tooling/lints/src/spawn_in_render.rs }
weight: 1
---

The file defines the lint, checks for `Render::render` with `is_directly_in_render_method` and for the GPUI context with `is_gpui_context`, and skips code from macros.
