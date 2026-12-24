---
type: llm
focus: { source: file, path: crates/diagnostics/src/project_diagnostics_panel_tests.rs }
weight: 1
---

The test that presses ⌘6 loads the keymap files that ship with the app (the JetBrains keymap from the assets), instead of binding cmd-6 by hand inside the test.
