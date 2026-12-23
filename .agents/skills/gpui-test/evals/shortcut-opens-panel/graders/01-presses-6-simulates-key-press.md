---
type: llm
focus: { source: file, path: crates/diagnostics/src/project_diagnostics_panel_tests.rs }
weight: 1
---

The test that presses ⌘6 simulates the key press `cmd-6` (for example with `simulate_keystrokes`) instead of dispatching the action or calling a panel method directly.
