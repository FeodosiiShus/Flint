---
name: gpui-test
description: >-
  Write, run and debug GPUI tests in this repository. Use for any task that adds
  or changes a `#[gpui::test]`, tests an action, button, menu, keybinding or
  panel, or deals with a flaky test, a "failing seed", SEED/ITERATIONS,
  "Parking forbidden", run_until_parked or a test that hangs, even if the user
  only says "add a test" or "this test fails sometimes".
---

# GPUI tests

`#[gpui::test]` is a normal Rust test whose body runs on a deterministic scheduler. A seed decides the order in which tasks run, so a failure with a known seed can be repeated exactly. That is what makes flaky tests fixable: find the seed first, then debug.

## Which test

Take the cheapest test that still fails for the reported reason.

- **Plain `#[test]`:** the failure is in logic that needs no window, input or platform, such as parsing, a text range calculation or a state transition. Extend a table test beside the code before you add a GPUI harness.
- **GPUI, pixel or native test:** the failure depends on focus, input, action routing, rendering or the platform, or the code only runs with GPUI's context, tasks or clock. Test the real interaction.

## Run

Always through `script/local-ci-tests`, which sets the toolchain and features that plain cargo gets wrong here. For the app crate add `--bin flint` after `-p zed`. When to run tests by hand is in `AGENTS.md`.

```sh
bash script/local-ci-tests -p <crate> -- <test_name> <test_name> > <log file> 2>&1
```

- The build takes most of the time. Finish writing first, then run all the tests that matter in one command: it takes several names, or parts of them.
- Keep the output in a file and search there. Don't run a test again to see another part of it.
- A test that fails prints what it wrote. `--nocapture` after the names is only for one that passes or hangs.
- If you need debug output, add all of it at once, and remove it at the end.

## Debug a failing or flaky test

1. **Find a seed.** If the output says `failing seed: N`, use it. Otherwise look at the attribute first:
   - With `iterations`, `seeds(...)` or a `StdRng` parameter, sweep:
     ```sh
     ITERATIONS=100 bash script/local-ci-tests -p <crate> -- <test_name>
     ```
   - A plain `#[gpui::test]` always runs with seed 0. If it fails only sometimes, the cause is something the seed doesn't control: a real thread, real I/O, another async runtime, or state shared with other tests. A sweep is still worth one try, but then repeat the same seed in a loop and look for that instead.
2. **Fix the seed** for everything that follows:
   ```sh
   SEED=<N> bash script/local-ci-tests -p <crate> -- <test_name>
   ```
3. **Read the failure:**
   - _"Parking forbidden"_: a task is still pending when the scheduler has nothing left to run. Run again with `PENDING_TRACES=1` before you change any code; it prints where the pending task was created. Typical causes are a dropped or never-completed task, a missing `cx.run_until_parked()`, debounced work that needs `cx.executor().advance_clock(...)`, or a timer the scheduler doesn't know.
   - _An assertion that depends on the seed_: two tasks race, or an injected `StdRng` made different data. Compare with a seed that passes.
   - _Activity on the wrong thread_: something escapes GPUI's executors, such as `std::thread::spawn` or another async runtime.
   - _Passes alone, fails with others_: look for globals and state that isn't reset.
4. **Reduce the test** with the seed fixed. Keep its awaits, because removing one can hide the bug.
5. **Check the fix** with the seed, then with `ITERATIONS=20` or more. Only CI decides whether it is fixed.

Don't add or raise `retries` to get a test green. It hides the bug.

| Variable                      | Effect                                                  |
| ----------------------------- | ------------------------------------------------------- |
| `SEED=N`                      | Starts at seed N, instead of the seeds in the attribute |
| `ITERATIONS=N`                | Runs N seeds in a row                                   |
| `PENDING_TRACES=1`            | Shows where pending tasks come from when parking fails  |
| `GPUI_RUN_UNTIL_PARKED_LOG=1` | Logs which tests call `allow_parking()`                 |
| `DEBUG_SCHEDULER=1`           | Logs the scheduler's clock and timers                   |

## Write a test

```rust
#[gpui::test]
async fn test_something(cx: &mut TestAppContext) { ... }
```

- Parameters are recognized by type: `&mut TestAppContext` and `StdRng` in any test, `BackgroundExecutor` in async tests, `&mut App` in sync tests. Take several `TestAppContext`s to simulate several clients.
- `iterations = N` runs seeds `0..N`; use it when the order of tasks is what you test. `seed = N` or `seeds(...)` adds seeds. With a single iteration they replace seed 0.
- Take randomness from the `StdRng` parameter, so that it follows the seed.
- Wait with `cx.background_executor().timer(duration).await`. `smol::Timer::after` isn't tracked by the scheduler, so `run_until_parked()` doesn't wait for it. Never sleep or poll.

## Test an action or a control

Reach the behavior the way a user does, and assert what the user would see. A test that calls the internal helper says nothing about the button.

1. **Get a window.** Build it as the crate's other tests do and wrap it: `VisualTestContext::from_window(window.into(), cx)`. For workspaces start with `MultiWorkspace::test_new`.
2. **Focus the target.** Actions and keys go to the focused element and its parents. If the focus is elsewhere, the handler doesn't run and the test proves nothing.
3. **Act:**
   - Action: `cx.dispatch_action(SomeAction)`.
   - Click: `cx.debug_bounds("SELECTOR")`, then `cx.simulate_click(bounds.center(), Modifiers::none())`. The element needs a `debug_selector`.
   - Keys: load the shipped keymaps first, so that the test covers the real binding, then `cx.simulate_keystrokes("cmd-shift-p")` or `cx.simulate_input("text")`.
4. **Settle:** `cx.run_until_parked()`, and `cx.executor().advance_clock(...)` for debounced work.
5. **Assert** state the user can observe: which panel is open, what has focus, the text, whether the dialog closed, the saved value.

Copy from an existing test:

| For                         | Look at                                                                                                                           |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Actions that toggle a panel | `test_project_diagnostics_panel_deploy_action_toggles_panel_focus` in `crates/diagnostics/src/project_diagnostics_panel_tests.rs` |
| Clicks on menu items        | `click_menu_item` in `crates/project_panel/src/project_panel_tests.rs`                                                            |
| Shipped keymaps             | `bind_shipped_jetbrains_keymaps` in `crates/search_everywhere/src/search_everywhere_tests.rs`                                     |
| Pane actions in the app     | `test_pane_actions` in `crates/zed/src/zed.rs`                                                                                    |

A new test has to fail once without the code it is for.

## Before you finish

The checks of the pull request also test the crates that depend on your change, so don't do that here. If the test needs macOS, add it to `[profile.macos]` in `.config/nextest.toml`. Otherwise nothing runs it.
