# Flint

Flint is a macOS-only fork of the Zed editor, written in Rust on the GPUI framework. The app is the crate `zed`, its binary is `flint`. Before you change Rust code, read `crates/AGENTS.md`: not every agent loads it by itself.

# Workflow

Every change goes the same way, on a Mac and in a cloud session. The `ship-change` skill has the commands.

1. Write the tests first, then the code that makes them pass.
2. Don't run tests on this machine. Compile at most the crate you edit, then push and open a pull request: the tests run in CI.
3. Wait with `script/ci-watch checks`, which ends at the first failed job. Fix it and push again at once, without waiting for the other jobs. Repeat until everything is green.
4. Merge with `script/ci-watch merge <number>` as soon as CI is green, without asking. Never merge before that.
5. If the app changed, publish it once from `main`, when everything planned is merged, and don't build single pull requests on macOS: `script/publish-mac` on a Mac, `script/ci-watch build` everywhere else.

- After a push GitHub still reports failures of the run that the push cancelled, most often "Checks result". Before acting on a CI notification, run `script/ci-watch status` and ignore every run that it calls OUT OF DATE.
- Run cargo and `ci-watch` in the background and end your turn when nothing else is left to do: you are woken when they finish. Waiting in the foreground with `sleep` or a loop hides a failure until the wait ends, so a Claude Code hook refuses it.

# Commands

- Run a test here only to debug a failure that CI reported and its log doesn't explain, such as a flaky seed. Run only that test, with `bash script/local-ci-tests -p <crate> <test>` (for the app: `-p zed --bin flint`). It sets the feature unification, toolchains and `test-support` features that plain cargo leaves out. Its result doesn't replace CI.
- For any other cargo command (`check -p <crate> --tests`) use this prefix. Without it every `-p` builds its own copy of gpui, project and editor and fills the disk:
  ```sh
  CARGO_UNSTABLE_FEATURE_UNIFICATION=true CARGO_RESOLVER_FEATURE_UNIFICATION=workspace RUSTC="$(rustup which rustc)" cargo +nightly-2026-03-21 <command>
  ```
- Feature unification hides missing feature declarations. After editing features or dependencies in a `Cargo.toml`, also run `cargo check -p <crate> --tests` without the prefix, and `cargo update --workspace --offline` to refresh `Cargo.lock`.
- Always pass `-p` or `--workspace`: at the repository root bare cargo commands select only `zed`.
- `cargo check -p <crate>` doesn't check the crates that depend on it. After changing a public API also run `cargo check -p zed`, or `--workspace --all-targets`.
- CI (`.github/workflows/checks.yml`) runs only for pull requests, only on Ubuntu, and never on pushes to `main`. It skips checks whose inputs are the same as on `main` or already passed in the same pull request. `script/ci-plan` works out the inputs; a file that a crate reads from outside its own folder has to be listed there.

# Size of files and functions

A Rust file has at most 1000 lines, a test file 1500, a function 150. `script/check-code-size` checks it before a push, in CI, and after each edit in Claude Code.

- What was already longer is listed in `.config/oversized-code.txt` and may only get shorter. To add to such a file, put the new code into a module of its own, or move at least as much out first.
- When the check is red because something grew, split it as the message says. When it only says that the list is out of date, or the list has a merge conflict, run `script/check-code-size --update` and commit the list.
- Never raise a limit, edit the list by hand, or hide code from the check. It compares with `main`.

# Rust and GPUI traps

These mistakes compile, but lose errors or work, or panic:

- Never discard an error with `let _ =`. Propagate it, handle it, or use `.log_err()` when it can be ignored but should be visible. Errors of async operations must reach the UI, so that the user sees what went wrong.
- Inside `entity.update(cx, |this, cx| ...)` use the inner `cx`. Updating an entity that is already being updated panics.
- A dropped `Task` is cancelled. Await it, store it in a field, or call `.detach()` or `.detach_and_log_err(cx)`.
- A dropped `Subscription` unsubscribes. Store it, usually in `_subscriptions: Vec<Subscription>`.

# Verification

A change is done when CI is green for the final commit and the pull request is merged. Reading the code or a run from before the last push don't count. Name the checks and their results in your reply; if one can't run, name it and what blocks it.

- Bug fix: push a test that reproduces the bug, see it fail in CI for the reported reason, then fix the bug and keep the test.
- New or changed action, button, menu item, keybinding, panel or dialog: test it by dispatching the real action or simulating real input, and assert what the user would see. The `gpui-test` skill has the patterns.
- Visual change: look at the rendered surface, in the app or in a pixel test. Compiling is not proof.
- Never delete, ignore or weaken an assertion to get green. If behavior changes on purpose, update its tests and say so. If a test was red before your change, report it.
- Every new test must be reachable from `checks.yml`. A test behind `target_os = "macos"`, or one that asserts a macOS-only code path, needs a term in `[profile.macos]` in `.config/nextest.toml`; on Ubuntu it is compiled out or passes without testing anything. A test behind a feature that no CI job enables never runs.

# Changes and documentation

- Keep a change to one behavior or fix, in the narrowest crate that owns it. No additions that weren't asked for.
- `README.md` is an overview for people. What a user can see or configure belongs on the matching page in `docs/`; update that page in the same change.
- Write for someone who uses the editor: what it does, how to turn it on, what the limits are. Leave out pixel sizes, IntelliJ source references, implementation details and the history of the change; those belong in code comments or the PR description.
- Copied or ported third-party code and icons must be listed in `docs/third-party.md`.

# Changing these instructions

- `AGENTS.md` is the source for every agent. `CLAUDE.md` next to it only imports it, so don't write there.
- Instructions for one part of the code go into an `AGENTS.md` in that folder, with a `CLAUDE.md` beside it that contains `@AGENTS.md`. Steps for one kind of task go into a skill: the folder is in `.agents/skills`, and `.claude/skills` has a link to it.
- Don't edit the instructions as part of a feature or fix. If you hit a trap that isn't obvious, came up more than once and can be stated as a concrete instruction, propose it under "Suggested AGENTS.md additions" in the PR description.
