# Flint

Flint is a macOS-only fork of the Zed editor, written in Rust on the GPUI framework. The app is the crate `zed`, its binary is `flint`. Before you change Rust code, read `crates/AGENTS.md`: not every agent loads it by itself.

# Workflow

Every change goes this way, on a Mac and in a cloud session. The `ship-change` skill has the commands.

1. Write the test first, from the report. Push it alone, see it fail in CI for the reported reason (for new behavior: because it is missing), and start the subagent `test-checker` on it. Then write the code that makes it pass.
2. Don't run tests on this machine. Compile at most the crate you edit, then push and open the pull request as a draft. A draft gets quick checks: formatting and the tests of the crates it edits.
3. Wait with `script/ci-watch checks`, which ends at the first failed job. Don't wait for the other jobs: push the fixes for everything known to be wrong together.
4. When the draft is green and you plan no more changes, mark it as ready. That starts the full checks, also without a new commit. If they show that more than a small fix is needed, turn it back into a draft.
5. As soon as the full checks are green, run `script/ci-watch merge <number>` in the background, from a checkout of `origin/main`, without asking. It merges, or queues and merges together with others, so don't merge `main` into the branch because it moved. A draft's checks or a run started by hand never allow a merge.
6. If the app changed, publish it once from `main`, when everything planned is merged: `script/publish-mac` on a Mac, `script/ci-watch build` everywhere else. No macOS builds of single pull requests. Only the last pull request before that raises `version` and runs `loq tighten`.
7. Don't call a version published before checking the file that people download: its program contains the commit of the release, and its screenshots show the change. If the file is wrong, tell the user at once and publish a corrected version before any other work.

- A pull request that conflicts with `main` gets no checks: merge `origin/main` into the branch and push.
- Performance and memory are measured by a workflow of their own, "Performance". Don't wait for it before merging. If it is red, `ci-watch merge` refuses: fix the slowdown, or leave the merge to the user if it is intended. If you merged before it finished, check it afterwards and fix a red one first, in the next pull request.
- CI has to stay fast. A pull request compiles only what differs from the build of `main` that `warm-cache.yml` saves. If a job compiles crates that nothing changed, find out why; don't split it over more machines or raise its time limit.
- A change of `rust-toolchain.toml`, `.cargo/config.toml` or `.github/actions/setup-rust/cargo-config.toml` makes every pull request compile everything until `warm-cache.yml` has finished on `main`. Make it a pull request of its own.
- A test must not pass only because the code is slow. Where an animation runs on the real clock or a git command of the app is still running, wait for its end instead of a fixed time.
- GitHub still reports failures of runs that a push cancelled. Before acting on a CI notification, run `script/ci-watch status` and ignore runs that it calls OUT OF DATE.
- Run cargo and `ci-watch` in the background and end your turn when nothing else is left to do: you are woken when they finish. A hook refuses waiting in the foreground with `sleep` or a loop, which hides a failure.

# Tools before scripts

Don't invent a script for a job that existing tools do, such as linting, UI testing, coverage or comparing pictures. Go through these steps in order and stop at the first one that works:

1. Search the web for how this is done properly today and which libraries and tools exist. Read their documentation and try the best candidates on this repository; a description alone isn't enough to choose.
2. Add the tool and configure it the way its documentation says.
3. If it lacks something, extend the tool itself: a rule, a plugin, a setting. A check that Clippy doesn't have becomes a lint in `tooling/lints` (skill `lint-creator`) or an ordinary test.
4. Write your own script only when none of this works. Keep it as small as possible, and say in the pull request what you tried and why it didn't fit.

If a script checks code or needs tests of its own, you most likely skipped a step. A short script that only starts a tool is fine.

# Commands

- Run a test here only to debug a failure that CI reported and its log doesn't explain, such as a flaky seed. Run only that test, with `bash script/local-ci-tests -p <crate> <test>` (for the app: `-p zed --bin flint`). It sets the feature unification, toolchains and `test-support` features that plain cargo leaves out. Its result doesn't replace CI.
- For any other cargo command (`check -p <crate> --tests`) use this prefix. Without it every `-p` builds its own copy of gpui, project and editor and fills the disk:
  ```sh
  CARGO_UNSTABLE_FEATURE_UNIFICATION=true CARGO_RESOLVER_FEATURE_UNIFICATION=workspace RUSTC="$(rustup which rustc)" cargo +nightly-2026-03-21 <command>
  ```
- Put these variables, and `CARGO_TARGET_DIR`, in front of the one command that needs them. Never `export` them: they stay in the shell and change every later build. 1.44.0 and 1.45.0 were released with the program of 1.35.0 because of that.
- Feature unification hides missing feature declarations. After editing features or dependencies in a `Cargo.toml`, also run `cargo check -p <crate> --tests` without the prefix, and `cargo update --workspace --offline` to refresh `Cargo.lock`.
- Always pass `-p` or `--workspace`: at the repository root bare cargo commands select only `zed`.
- `cargo check -p <crate>` doesn't check the crates that depend on it. After changing a public API also run `cargo check -p zed`, or `--workspace --all-targets`.
- CI (`.github/workflows/checks.yml`) runs for pull requests or by hand, only on Ubuntu, and never on pushes to `main`. Clippy checks the code for macOS there too. It skips checks whose inputs are the same as on `main` or already passed in the same pull request. `script/ci-plan` works out the inputs; a file that a crate reads from outside its own folder has to be listed there.

# Limits for code

loq (`loq.toml`) allows at most 1000 lines in a file (1500 with tests); Clippy and our lints in `tooling/lints` allow 150 lines in a function and 10 levels of nesting. They forbid `unwrap` outside tests, `let _ =` on a result, and `mod.rs`.

- The linters run by themselves on the crates you changed: Clippy when you end your turn, and before a push also the check for long files. When they can't run, a note says so and CI does it.
- Never add a rule for a file to `loq.toml` or raise a number there.
- Never add `#[allow]` or `#[expect]` for these rules, and never raise a limit or the number in a `reason`. Move one topic into a module of its own, or a step of the function into a function named after what it does. Replace `unwrap` with `?` or a handled case, or say with `.expect("why")` why it can't fail.
- Older code has an `expect` for what it breaks. It also hides the same mistake in code you add there, so put new code into a function or file of its own. When the linter says that an `expect` is unfulfilled or not needed, remove it.
- A crate without old problems has a `forbid` for these rules at its root. Keep it. In a new crate copy it from another one, and set `lints.workspace = true`.

# Rust and GPUI traps

These mistakes compile, but lose errors or work, or panic:

- Never discard an error with `let _ =`. Propagate it, handle it, or use `.log_err()` when it can be ignored but should be visible. Errors of async operations must reach the UI, so that the user sees what went wrong.
- Inside `entity.update(cx, |this, cx| ...)` use the inner `cx`. Updating an entity that is already being updated panics.
- A dropped `Task` is cancelled. Await it, store it in a field, or call `.detach()` or `.detach_and_log_err(cx)`.
- A dropped `Subscription` unsubscribes. Store it, usually in `_subscriptions: Vec<Subscription>`.

# Verification

A change is done when the full checks are green for the final commit and the pull request is merged. Reading the code or a run from before the last push don't count. Name the checks and their results in your reply; if one can't run, name it and what blocks it.

- Bug fix: one test is the proof, red in CI for the reported reason before the fix and green, unchanged, after it. In between, start the subagent `test-checker` on it.
- New or changed action, button, menu item, keybinding, panel or dialog: test it by dispatching the real action or simulating real input, and assert what the user would see. The `gpui-test` skill has the patterns.
- Visual change: look at the rendered surface, in the app or in a pixel test. On Ubuntu, use the running app with the `ui-check` skill. Compiling is not proof.
- Never delete, ignore or weaken an assertion to get green. If behavior changes on purpose, update its tests and say so. If a test was red before your change, report it.
- A test protects a behavior that a user or a caller would notice, and fails when it breaks. None for constants, defaults, derives, getters, serde or std.
- Several inputs of one function are one table test. Extend the test that covers it before adding one.
- Tests stand next to what they test: no `*_extra_tests`, `*_deep_tests` or `*_coverage_tests` files.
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
