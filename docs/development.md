# Building and releasing Flint

Flint is built only for macOS on Apple Silicon (`aarch64-apple-darwin`). The Rust code also compiles and is tested on Linux, but there is no Linux app.

## Set up a Mac

You need Xcode and [rustup](https://rustup.rs). Then, in the repository:

```sh
xcodebuild -downloadComponent MetalToolchain
rustup toolchain install
rustup toolchain install "$(awk -F'"' '/^channel/ {print $2}' tooling/lints/rust-toolchain.toml)" --profile minimal
cargo install --locked cargo-nextest
```

The second toolchain is a pinned nightly. Its Cargo builds the whole workspace with one set of features, so different commands share one build in `target/` instead of each making their own.

Start a debug build with:

```sh
cargo run -p zed
```

The first build also downloads and compiles FFmpeg, which takes a few minutes. On Linux this needs `nasm`, `libclang` and the ALSA headers (`nasm`, `libclang-dev` and `libasound2-dev` on Ubuntu).

`target/` grows quickly. If [cargo-sweep](https://github.com/holmgr/cargo-sweep) is installed, the test script keeps it under 100 GB; `cargo sweep --maxsize 100GB .` does the same by hand.

## Test

| What                                                          | Command                                                       |
| ------------------------------------------------------------- | ------------------------------------------------------------- |
| One crate, or one test in it                                  | `bash script/local-ci-tests -p <crate> [<test name>]`         |
| The app crate                                                 | `bash script/local-ci-tests -p zed --bin flint [<test name>]` |
| Everything your changes affect                                | `bash script/local-ci-tests --affected`                       |
| The same, compared with a branch                              | `bash script/local-ci-tests --affected --base origin/main`    |
| Tests that need macOS, for crates changed since `origin/main` | `bash script/local-ci-tests --macos`                          |
| All tests that need macOS                                     | `bash script/local-ci-tests --macos --all`                    |

`bash script/check-static` runs the checks that build nothing: formatting, typos, shell scripts, keymaps, licenses, protobuf files and unused dependencies. It needs `typos`, `shellcheck`, `pnpm`, `buf` and `cargo-shear`. To run it before every commit, save this as `.git/hooks/pre-commit` and make the file executable:

```sh
#!/bin/sh
exec bash script/check-static
```

`bash script/clippy` runs Clippy and, if `cargo-dylint` and `dylint-link` are installed, the project's [own lints](../tooling/lints/README.md).

## Continuous integration

| Workflow                                                  | When it runs                                                       | What it does                                                                                                            |
| --------------------------------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| [`checks.yml`](../.github/workflows/checks.yml)           | On every pull request, or by hand                                  | Formatting, a compile check, Clippy, custom lints, a security audit, performance and memory checks, and the tests of the affected crates, all on Ubuntu |
| [`build-macos.yml`](../.github/workflows/build-macos.yml) | By hand                                                            | The app, and then the macOS tests, on one Mac runner                                                                    |
| [`warm-cache.yml`](../.github/workflows/warm-cache.yml)   | Twice a week, and when dependencies or toolchains change on `main` | Fills the build caches that pull requests use                                                                           |

Pushes to `main` and to branches without a pull request are not checked. [`script/ci-plan`](../script/ci-plan) decides which crates a pull request affects and splits their tests into at most 10 parallel jobs.

Tests that need macOS are listed in the `macos` profile of [`.config/nextest.toml`](../.config/nextest.toml). They run with the macOS build, not on pull requests.

### Performance and memory

Pull requests open, edit and scroll large files and large diffs, and stream, edit, type, scroll and switch sessions in the Agents window, using the scenarios in [`crates/performance_checks`](../crates/performance_checks). The checks fail when:

- the interface thread needs over 10% more processor instructions for one of them than on the base branch ("Performance", one job for each scenario);
- opening and closing an editor or an agent session again and again keeps more and more memory ("Memory").

Both versions of a scenario run on the same machine, because the number of instructions also depends on the processor.

Instructions are counted with [Gungraun](https://gungraun.github.io/gungraun/) and Valgrind instead of measuring time, because the speed of the CI machines varies. Work on other threads, waiting and the graphics card are not counted. The numbers of each scenario are in the summary of its job. When a change is slower on purpose, say why in the pull request.

Valgrind doesn't run on Apple Silicon, so on a Mac only the memory check works:

```sh
cargo test -p performance_checks --features bench-support --profile release-fast --test memory
```

Tests also fail on CI when something still holds a GPUI entity after the app has closed. To see where such a handle was created, run the test with:

```sh
GPUI_LEAK_DETECTION=1 LEAK_BACKTRACE=1 bash script/local-ci-tests -p <crate> <test name>
```

## Publish a build

On a Mac with `gh auth login` done and write access to the repository:

```sh
script/publish-mac
```

This takes the newest `main`, runs all macOS tests, builds the app and publishes it as the latest release, `vX.Y.Z`. The number is `version` in `crates/zed/Cargo.toml`, and the tag is created with the release. If a test fails, nothing is published. The build happens in a separate git worktree, `/Users/Shared/Flint-publish`, so your own checkout and its uncommitted changes don't matter. Set `FLINT_PUBLISH_WORKTREE` to use another folder outside your home directory.

`script/publish-mac --build-only` stops before publishing and prints where the DMG is.

Each version is published once. Before the next release, raise `version` in `crates/zed/Cargo.toml`, update `Cargo.lock` and get both files into `main`:

```sh
cargo update --workspace --offline
```

Without a Mac, open Actions → Build macOS → Run workflow. Run from `main` it publishes the same release as `script/publish-mac`. From any other branch, take the `flint-macos-aarch64` artifact from the run. The artifact is there as soon as the app is built; the tests run after that, and a failed test keeps the release from being published.

### The signing certificate

macOS ties the permissions you give an app, such as App Management or access to folders, to the app's signature. Every Flint release is signed with the same self-signed certificate, "Flint Release Signing", so an update keeps them. An app signed without it (ad hoc) loses them each time it is replaced.

The certificate is not from Apple. It only proves that two builds come from the same place, and it does not have to be trusted on the Mac.

- GitHub Actions reads it from the repository secrets `FLINT_SIGNING_CERTIFICATE` (the `.p12` file in base64) and `FLINT_SIGNING_CERTIFICATE_PASSWORD`.
- On a Mac, `script/publish-mac` and `script/bundle-mac` take it from the keychain. To move it to another Mac, export "Flint Release Signing" from Keychain Access as a `.p12` file and open that file there.
- `script/bundle-mac` without the certificate signs ad hoc; with `-s` it stops instead.

Keep a copy of the certificate. A new one means a new value for `release_certificate_sha1` in `script/bundle-mac`, and everyone has to give the permissions again.

## Check the interface with a script

Flint can play a list of UI steps in the real app and save screenshots of its own windows. It needs no Screen Recording permission and works while the window is covered.

```sh
FLINT_UI_SCRIPT=script/ui-scripts/surfaces.json FLINT_UI_SCRIPT_OUTPUT=target/ui-script \
    target/debug/flint --user-data-dir target/ui-script/data script/ui-scripts/fixture
```

The app quits when the script ends. If a step fails, the reason is in `error.txt` in the output folder.

The script is JSON with a `steps` list. [`surfaces.json`](../script/ui-scripts/surfaces.json) is a short example.

| Step                                                              | What it does                                                                           |
| ----------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| `{"wait": {"milliseconds": 500}}`                                 | Waits                                                                                  |
| `{"action": {"name": "command_palette::Toggle"}}`                 | Runs an action, with optional `arguments`                                              |
| `{"keystrokes": {"keys": "cmd-shift-p escape"}}`                  | Presses keys                                                                           |
| `{"open": {"path": "src/main.rs"}}`                               | Opens a file, relative to the first project folder                                     |
| `{"open_project": {"path": "../other"}}`                          | Opens a project                                                                        |
| `{"click": {"x": 600, "y": 300, "right": true}}`                  | Clicks, measured from the top left of the window; a negative `x` counts from the right |
| `{"hover": {"x": 415, "y": 240}}`                                 | Moves the mouse                                                                        |
| `{"scroll": {"x": 600, "y": 300, "delta_x": 0, "delta_y": -200}}` | Scrolls                                                                                |
| `{"capture": {"name": "palette"}}`                                | Saves a screenshot of every Flint window                                               |
| `{"film": {"name": "branches", "frames": 24}}`                    | Records consecutive frames and logs whether the surface flickered                      |
| `{"repeat": {"times": 100, "steps": []}}`                         | Repeats steps                                                                          |
| `{"memory": {"label": "x"}}`, `{"frame_times": {"label": "x"}}`   | Logs memory use or frame drawing times                                                 |
| `"quit"`                                                          | Quits the app                                                                          |

Input steps and `capture` draw three frames afterwards; `"frames": n` changes that.

Two more scripts are worth knowing:

- [`flicker.json`](../script/ui-scripts/flicker.json) films popups, dialogs and tool windows. Run it after changing any of them, in a release build and with `FLINT_READY_GATE_DEADLINE_MS=5000`.
- [`leak-check.json`](../script/ui-scripts/leak-check.json) opens and closes popups 200 times and logs memory along the way. Judge it by the growth between checkpoints: `leaks` reports large Rust hash maps as leaks when they aren't.

Measure speed in a release build (`--release` or `--profile release-fast`).
