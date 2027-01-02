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

### Limit the disk space

Cargo never deletes old build files, so they can take hundreds of gigabytes. To set a hard limit, keep them on a volume of their own with a quota. It shares the free space of the disk and takes only what is stored on it:

```sh
diskutil apfs addVolume "$(diskutil info -plist / | plutil -extract APFSContainerReference raw -)" APFS RustBuild -quota 60g
```

Then add this to `~/.cargo/config.toml`:

```toml
[build]
build-dir = "/Volumes/RustBuild/{workspace-path-hash}"
incremental = false
```

It applies to every Rust project on the Mac. Finished programs and the DMG are still in `target/`.

Most of the space goes to incremental compilation. Without it, compiling a crate again after a change takes longer. `script/local-ci-tests` never uses it.

When the volume is full, builds stop with "No space left on device". `cargo clean` deletes the build files of the repository it runs in.

## Test

The tests run in GitHub Actions for every pull request, so there is no need to run them on your own machine, or to wait for them. Open the pull request and turn on auto-merge:

```sh
gh pr create
gh pr merge --auto --merge <number>
```

GitHub merges it as soon as the check "Checks result" is green for its latest commit. The branch doesn't have to contain the newest `main`. After a failure, push the fix: auto-merge stays on. `gh run watch <run>` shows the checks while they run, and `gh run view <run> --log-failed` the reason of a failure.

This needs two settings of the repository on GitHub: "Allow auto-merge" under General, and a ruleset for `main` that requires the status check "Checks result". Leave "Require branches to be up to date before merging" off, or every merge sends all other pull requests back to the checks. The ruleset shouldn't let anyone bypass it, because auto-merge may not wait for a check that you are allowed to skip.

Some tests make random changes to a text or a folder and compare the result with a simpler way to get it. On pull requests they always use the same seeds. "Random seeds" tries 200 new ones for each of them every week. A failure there is a bug on `main`. The log names the seed, and `SEED=<number>` in front of the command below repeats it.

To debug a test by hand:

| What                                                          | Command                                                       |
| ------------------------------------------------------------- | ------------------------------------------------------------- |
| One crate, or one test in it                                  | `bash script/local-ci-tests -p <crate> [<test name>]`         |
| The app crate                                                 | `bash script/local-ci-tests -p zed --bin flint [<test name>]` |
| Everything your changes affect                                | `bash script/local-ci-tests --affected`                       |
| The same, compared with a branch                              | `bash script/local-ci-tests --affected --base origin/main`    |
| Tests that need macOS, for crates changed since `origin/main` | `bash script/local-ci-tests --macos`                          |
| All tests that need macOS                                     | `bash script/local-ci-tests --macos --all`                    |
| The tests that open windows and take the focus                | `bash script/local-ci-tests -p gpui_macos --test window_activation -- --ignored` |
| The app in a finished DMG                                     | `script/test-mac-app <path to the DMG>`                       |
| The scripts in `script/`                                      | In a virtualenv, `python -m pip install --require-hashes -r script/tests/requirements.txt -r script/agent-requirements.txt`, then `python -m pytest -n 8 script/tests` |

The **Test the scripts** job installs OMP and its Linux isolation tools with `script/agent-install`. It enables the integration tests with `AGENT_SCRUB_TEST=1` and sets `AGENT_FACTORY_PYTHON` to the virtualenv interpreter. See the [factory guide](../.agents/skills/delegate/SKILL.md) for dispatch, review and merge behavior.

`bash script/check-static` runs the checks that build nothing: formatting, typos, shell scripts, keymaps, licenses, protobuf files and unused dependencies. It needs `typos`, `shellcheck`, `pnpm`, `buf` and `cargo-shear`. The crate-size check is not part of it: it archives the whole base tree and counts it and this tree with tokei, which is too much for every commit; it runs in the job "Format and dependencies" and by hand (see "Limits for code" below), and needs `tokei` 13.0.0 and git history for `origin/main` (without `--base` it compares with the merge base of `origin/main` and `HEAD` and stops when it cannot find it). To run `check-static` before every commit, save this as `.git/hooks/pre-commit` and make the file executable:

```sh
#!/bin/sh
exec bash script/check-static
```

### Limits for code

| Rule                                                        | Limit                            | Checked by                              |
| ----------------------------------------------------------- | -------------------------------- | --------------------------------------- |
| Lines of a file                                             | 1000, or 1500 for a file of tests | [loq](https://github.com/jakekaplan/loq), [`loq.toml`](../loq.toml) |
| Lines of Rust in a crate                                    | 10,000 for a new crate; a crate above it may not grow | [tokei](https://github.com/XAMPPRocky/tokei) 13.0.0, [`script/check-crate-sizes`](../script/check-crate-sizes), job "Format and dependencies" |
| Lines of code in a function                                 | 150                              | Clippy, `too_many_lines`                |
| Blocks inside each other                                    | 10                               | Clippy, `excessive_nesting`             |
| Cyclomatic complexity of a function                         | 8                                | [lizard](https://github.com/terryyin/lizard) 1.26.2, the hook |
| Cognitive complexity of a function                          | 8                                | Clippy, `cognitive_complexity`          |
| Code outside tests that can panic                           | None in new code, see below      | Clippy and Dylint                       |
| `let _ =` on a result or another value that has to be used  | None                             | Clippy, `let_underscore_must_use`       |
| Modules named `mod.rs`                                      | None                             | Clippy, `mod_module_files`              |

Code that is older than these rules has an `#[expect]` for what it breaks. The linter doesn't see new cases of the same rule in the code that the attribute covers. The linter reports the attribute once it isn't needed any more; then remove it.

A crate may have at most 10,000 lines of Rust without tests, benches and examples, counted by [tokei](https://github.com/XAMPPRocky/tokei) 13.0.0 (`code` + `comments` + `blanks`, one run over the whole tree, the crates from `cargo metadata`). Files that are only declared as a test module (`#[cfg(test)]`) are left out with the same function `script/ci-plan` uses (`test_only_files`), because tokei doesn't know test modules. A crate that already has more may not grow compared with `main`; a crate below the limit may not go over it. So moving code stays possible only into a crate that still has room, and a new crate above the limit is rejected. The check is [`script/check-crate-sizes`](../script/check-crate-sizes) in the job "Format and dependencies"; it refuses any tokei other than 13.0.0. To run it by hand, install tokei (`cargo install --locked tokei --version 13.0.0`) and run `script/check-crate-sizes --base origin/main` (without `--base` it compares with the merge base of `origin/main` and `HEAD` and fails when that cannot be found, instead of comparing the tree with itself). Crates are matched between the base and this tree by their manifest directory, falling back to the name, so renaming or moving a crate compares it with itself. The error names the crate, its lines, how many more than on `main` and the limit, for example: `crate git_ui has 90,112 lines, 212 more than on main. Limit for new crates 10,000: put the new code into a crate for its topic`.

A file that was longer before the limit has a rule of its own in [`loq.toml`](../loq.toml) with the most lines it may have. Never add such a rule or raise a number; a reviewer looks for that. After a file got shorter, `pipx run loq==0.2.0 tighten` lowers the number. `pipx run loq==0.2.0 check` checks every Rust file without compiling anything, also the code for macOS. Remove an `expect(file_too_long)` that you come across: nothing reads it, and Dylint warns that it is unfulfilled.

Crates that keep a rule everywhere forbid breaking it at the top of their main file, so no attribute can switch it off there. In the other crates a new `#[allow]`, `#[expect]` or `#[warn]` for any lint or group is rejected, also in tests, inside `cfg_attr` and `macro_rules!`. The same goes for `cfg(clippy)`, `cfg(not(clippy))` and `cfg(dylint_lib = ..)`, for `#[rustfmt::skip]`, for `include!` of a `.rs` file, for `#[path]` to a file outside the crate, and for comments that switch a tool off (`ast-grep-ignore`, `#lizard forgives`, and that of `loq` if it ever gets one). A new `clippy.toml`, `.clippy.toml`, `whitelizer.txt` or `.lizardignore` is rejected too; the two `clippy.toml` files that exist may still be edited. Change the code instead; for `dead_code` on one platform use `cfg(target_os = ..)` or delete the item. Exemptions that exist may only disappear: when code moves, its exemption moves with it, counted per lint, so removing one for lint A and adding one for lint B is blocked. Generated files are not an exception: if one needs an exemption, say so in the review and leave the check red.

### Code that can panic

A panic closes the whole app, with every window. New and changed lines of the code that ships may not contain:

| Code                                                       | Instead                                                      |
| ---------------------------------------------------------- | ------------------------------------------------------------ |
| `.unwrap()`                                                | `?`, `let ... else`, `unwrap_or`                             |
| `items[i]`, `&items[a..b]`, `map[&key]`                    | `.get(..)`, or iterate                                       |
| `&text[a..b]`, `split_at`                                  | `.get(a..b)`, `strip_prefix`, `split_once`, `char_indices`   |
| `.get(i).expect(..)`, `.first().unwrap_or_else(\|\| panic!())` | Handle the missing element                                   |
| `panic!`, `todo!`, `unimplemented!`                        | Return an error                                              |
| `instant - duration`                                       | `checked_sub` or `saturating_duration_since`                 |

`.expect("why")` is still allowed for what the code around it guarantees. Tests, benchmarks, examples and `test-support` code may panic.

No attribute switches this off. [`script/check-code-rules`](../script/check-code-rules) lets Clippy report every such place in the jobs "Clippy" and "Clippy for macOS", in the same run that denies warnings, also under an `#[expect]`, and fails for those on a line that the pull request adds or changes. The job "Dylint" does the same with our own lint `disguised_indexing`, which finds what Clippy doesn't see. Older code stays as it is until someone changes its line. Code that moves to another file counts as new. `unwrap` and `todo!` also fail when the `#[expect]` above them is removed.

A place that becomes able to panic although its line didn't change, because a type changed elsewhere, isn't found. Only a crate that forbids the rule is safe from that.

To look for new places on your own machine: `script/check-code-rules cargo clippy -p <crate>`.

[`script/check-code-rules --all`](../script/check-code-rules) counts every violation of the code rules in the workspace, including the old ones that sit under an `#[allow]` or `#[expect]`, and the old exemptions themselves as a line of its table. It does not compare with `main`; instead it reads the JSON messages of Clippy and Dylint from the normal runs, so nothing is compiled twice, and unions the findings for Linux and macOS by rule, file, line and column. A workspace member that doesn't appear in those messages is an error.

The table has the columns `rule`, `places` and `crates`, followed by the total, and the command fails unless the total is 0. `--all --json <file>` writes every finding with its rule, crate, file, line, column and message (and the exemption attributes with their `allow` or `expect` level), so that cleanup tasks can be made from them. `--all --compare <file>` also reports how the total differs from a JSON written by an earlier run, and CI writes the table into the job summary together with the change of the total against `main`. To produce the input locally:

```sh
CODE_RULES_MESSAGES=target/clippy.json script/check-code-rules cargo clippy --locked --workspace
CODE_RULES_MESSAGES=target/clippy-macos.json script/clippy-for-macos
CODE_RULES_MESSAGES=target/dylint.json script/lint-own-rules
script/check-code-rules --all target/clippy.json target/clippy-macos.json target/dylint.json
```

CI shows this table in the job summary of "Checks", with the change of the total against the last build of `main`, when the run had all three linters. Otherwise it says that there is no table. The table is information and fails nothing: for that CI adds `--report`.

### Checks before an agent finishes

Claude Code, Codex and omp run fast Rust checks before finishing a coding task and send problems back to the agent to fix. The checks build nothing and change no source files. A tool that isn't installed is named and skipped, and the pull request's checks cover its part. To find problems before pushing, install the tools:

| Tool                                                     | Install                                      |
| -------------------------------------------------------- | -------------------------------------------- |
| [rustfmt](https://github.com/rust-lang/rustfmt)          | `rustup component add rustfmt`               |
| [ast-grep](https://ast-grep.github.io/guide/quick-start) | `brew install ast-grep`                      |
| [loq](https://github.com/jakekaplan/loq)                 | `cargo install --locked loq --version 0.2.0` |
| [lizard](https://github.com/terryyin/lizard)             | `pipx install lizard==1.26.2`                |
| [Bun](https://bun.sh/docs/installation)                  | `brew install oven-sh/bun/bun`               |

The hook checks formatting, the limits for files, functions and nested blocks, the cyclomatic complexity of a function, `mod.rs` files, the `dbg` and `todo` macros, code that can panic, new attributes that switch off a rule, whether a rule configuration got looser than at the base commit, and calls that [`clippy.toml`](../clippy.toml) disallows when they are written with their full path. The loosening check covers `[workspace.lints]` in the root `Cargo.toml`, `lints.workspace = true` in member manifests, thresholds and disallowed entries in both `clippy.toml` files, numbers and path rules in [`loq.toml`](../loq.toml) (a renamed file may take its rule along at the same or a smaller number), rule directories and ast-grep rules, the rules in `tooling/fast-lints/src/code-rules.js`, the registration of our own lints, and `--cap-lints`, `-A` and `--allow` in rustflags. It names the file and the value; it does not decide who may merge a deliberate loosening, and there is no switch in the repository that turns it off. Except for the formatting and the macros, only what touches lines that the branch changed is reported, so older code doesn't block you. The hook reads the source only, so it can't see types or what macros expand to, and Clippy still runs the same rules for pull requests. The job "Format and dependencies" runs the checks of the hook again, so nothing is gained by working without it.

A function's cyclomatic complexity counts its decisions: each `if`, loop, `match` arm, `&&`, `||` and `?` adds one, and the function itself is one. A closure's decisions count towards the function that contains it. When a function is over 8, split it.

Claude Code and local Codex sessions check both the main agent and coding subagents. Claude Code also checks before a subagent hands back its report. Codex asks whether you trust the project hooks: open `/hooks` and allow them again after their definition changes. Local command hooks do not cover Codex Cloud.

The check covers changed and new Rust files on the branch, compared with `origin/main` when available. In a shared working tree this includes other agents' unfinished files; use separate worktrees when agents need independent checks.

In omp 19.8.15, the main agent is checked before finishing, and a subagent is checked before submitting through `yield`. Subagents that return plain text have no blocking completion hook in that version; the main agent still checks the combined changes before handing the task back to you.

The checks are in `tooling/fast-lints`. To run them by hand, use `bun tooling/fast-lints/bin/check.js`; [its instructions](../tooling/fast-lints/AGENTS.md) say how to test them and the hooks.

Pull requests check every file on Ubuntu, also the code that is only compiled on macOS: the job "Clippy for macOS" runs [`script/clippy-for-macos`](../script/clippy-for-macos), which compiles the C libraries for a Mac with [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild). It links nothing and doesn't compile the Metal shaders. Dylint only sees the code that is compiled on Linux. On a Mac, `bash script/clippy` runs Clippy.

`bash script/clippy` runs Clippy and, if `cargo-dylint` and `dylint-link` are installed, the project's [own lints](../tooling/lints/README.md).

## Compare the windows with the design

`script/design-picture` draws the code window (bottom side closed, then open) and the Agents window into `target/design-pictures/`, at the size of the pictures in the design folders: 2268 × 1418 pixels, in the dark theme. For each design picture it also writes `compare-<picture>.png`: the design on the left or above, the real window on the right or below, then the same places twice as large. It works on macOS and in a Linux container without a screen or a GPU, where it installs the Vulkan driver (`mesa-vulkan-drivers`) with `apt-get` if there is none. The fonts, icons and themes are the ones the app ships. On Linux text is a little thinner than on a Mac.

## Continuous integration

| Workflow                                                  | When it runs                                                       | What it does                                                                                                            |
| --------------------------------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| [`checks.yml`](../.github/workflows/checks.yml)           | On every pull request, or by hand                                  | Formatting, unused dependencies, a security audit when the locked versions changed, a compile check of the app, Clippy for Linux and macOS, custom lints, and the tests of the affected crates, all on Ubuntu |
| [`performance.yml`](../.github/workflows/performance.yml) | On every pull request, or by hand                                  | Measures the speed, memory and redraws of the app, separately from the checks |
| [`mutants.yml`](../.github/workflows/mutants.yml)         | After the checks of a pull request that changes Rust code passed   | Reports [which changed lines the tests don't check](#find-weak-tests)                                                   |
| [`audit.yml`](../.github/workflows/audit.yml)             | Every day on `main`, or by hand                                    | Looks for new security advisories about the dependencies that are already in use |
| [`coverage.yml`](../.github/workflows/coverage.yml)       | Every Sunday on `main`, or by hand                                 | Reports [where tests are missing the most](#find-code-without-tests)                                                    |
| [`random-seeds.yml`](../.github/workflows/random-seeds.yml) | Every Saturday on `main`, or by hand | Runs the tests that make random changes with [seeds they haven't had yet](#test) |
| [`build-macos.yml`](../.github/workflows/build-macos.yml) | By hand                                                            | The macOS tests, the app, and a test of that app, on one Mac runner                                                     |
| [`measure-main.yml`](../.github/workflows/measure-main.yml) | On every push to `main` | Measures the speed of `main`, for pull requests to compare with |
| [`warm-cache.yml`](../.github/workflows/warm-cache.yml)   | After every merge that changes code, and twice a week from scratch | Builds `main` and keeps the result, so that pull requests only compile what they change |

Pushes to `main` and to branches without a pull request are not checked.

The dependency audit in the CI workflows ignores only [RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724), configured in [`.cargo/audit.toml`](../.cargo/audit.toml). It affects `zbus` 5.19.0 and 6.7.0, which the workspace uses only through `gpui_linux`; `gpui_platform` depends on `gpui_linux` only on Linux, so the macOS app doesn't build or ship them. The risk is accepted for Linux CI and test runs only. Remove the ignore once the Linux dependency chains use `zbus` 6.9.0 or newer, the first fixed release. Other advisories remain enforced, and `cargo audit` warns when the ignore is no longer needed.

[`script/ci-plan`](../script/ci-plan) decides what a pull request has to run and splits the tests into at most 9 parallel jobs, or 4 while another full run works or waits. A check is skipped when nothing it depends on differs from `main`, or when it already passed for the same code earlier in the same pull request:

- A change to a crate runs its tests and those of the crates built on it. A change that is only in tests runs just that crate.
- After a failure, the next push repeats what failed and what the push changed.
- One updated dependency only affects the crates that use it. A new version number of the app alone runs nothing.
- Documentation runs nothing, also inside a crate. A Markdown file that the code includes counts like code, or for the crate's own checks if it is only the crate's documentation.
- The settings of the audit and of the formatter run only that check.
- Changes to the checks themselves, to the toolchain or to build profiles run every check and test. So does starting the workflow by hand. A change of `checks.yml` or `run-checks.yml` alone measures nothing.
- The tests of the scripts, in [`script-tests.yml`](../.github/workflows/script-tests.yml), run unless only code of crates and files below `assets/` changed that they don't read.
- A job of [`run-checks.yml`](../.github/workflows/run-checks.yml) that changed repeats only its own checks. What every job shares, or a job that `ci-plan` doesn't know, repeats everything.

At most eight full runs work at the same time. Others wait for their turn in the order they came, without taking a runner. A new push goes to the end of the queue. Pull requests that change nothing the larger checks depend on don't wait. Closing a pull request cancels its run. The number of runs and of parallel test jobs is in one line of `script/ci-plan`, at `FULL_RUN_SLOTS`. The jobs themselves are in [`run-checks.yml`](../.github/workflows/run-checks.yml).

A pull request is checked together with the `main` of its last push, not of its merge. Two pull requests that are green alone can therefore break `main` together. `warm-cache.yml` builds `main` after every merge and fails then. GitHub's own merge queue would rule this out, but it only exists for repositories of an organization.

### Why a pull request compiles only what it changes

Every job starts on an empty machine. Without help, each of them would compile all crates of Flint again: the tests once for every machine, Clippy, our own lints and the performance checks. Instead, `warm-cache.yml` builds `main` after every merge and saves the `target` folder. A job of a pull request restores the newest one.

Cargo compiles a crate again when one of its files is newer than the last build, and in a fresh checkout every file is new. So [`script/ci-source-times`](../script/ci-source-times) remembers the time of every file and folder together with the build, and gives it back to those that have the same content in the pull request. Everything else counts as changed. `cargo-hold` and `timelord`, which do the same, leave out folders. Then `proto`, whose build script watches a folder, and every crate built on it were compiled again each time.

- The programs of the tests aren't saved, because they take several gigabytes. Each job links those it runs.
- The build settings for these jobs are in [`cargo-config.toml`](../.github/actions/setup-rust/cargo-config.toml).
- After a change of the toolchain or of these settings nothing can be reused until `warm-cache.yml` has finished once on `main`. Until then the jobs take about half an hour.
- To build from scratch by hand: Actions → Build main for pull requests → Run workflow, with "start-fresh".

Tests that need macOS are listed in the `macos` profile of [`.config/nextest.toml`](../.config/nextest.toml). They run with the macOS build, not on pull requests.

Some of them open real windows, take the focus and switch to full screen. Outside GitHub Actions these are skipped, so that they don't get in the way of your work. Run them by hand after changing how windows open, switch or go full screen, and don't touch the Mac until they finish.

### Performance and memory

Pull requests open, edit and scroll large files and large diffs, and stream, edit, type, scroll and switch sessions in the Agents window, using the scenarios in [`crates/performance_checks`](../crates/performance_checks). The checks fail when:

- the interface thread needs over 10% more processor instructions for one of them than on the base branch;
- one of them draws the window more or less often than the numbers in [`tests/frames.rs`](../crates/performance_checks/tests/frames.rs) say;
- opening and closing an editor or an agent session again and again keeps more and more memory.

The `Performance` workflow builds its programs once in the job "Build the programs". The jobs "Performance (editor)" and "Performance (agents_and_window)" run the two groups of scenarios and compare them with the base branch. "Memory and redraws" runs the memory check and the frame check. Each measuring job downloads the programs. A measuring job sets up Rust only when it has to build the missing base branch.

The numbers of the base branch usually come from the pull request that was merged last, or else from the run of `measure-main.yml` after the merge. When several pull requests are merged in a row, `main` is measured for the one being measured and then for the newest only. A pull request looks for numbers of its base in the background while it measures the branch. It waits for numbers that are being measured right now, for a limited time. It builds the base branch itself only when there are none. Both versions run the scenarios of the pull request, unless those don't compile on the base branch; then a warning says so.

A measurement that passed in the same pull request for the same inputs is skipped, per job. A changed base repeats the comparison. Starting the workflow by hand measures everything. Nothing waits for the performance workflow, neither a merge nor the work after it. Slowdowns that got into `main` are fixed before the next version is published.

Instructions are counted with [Gungraun](https://gungraun.github.io/gungraun/) and Valgrind instead of measuring time, because the speed of the CI machines varies. Work on other threads, waiting and the graphics card are not counted. The numbers of each scenario are in the summary of the job, and every scenario that got slower has its own error. When a change is slower on purpose, say why in the pull request.

Frames are counted because one more redraw can cost less than 10%. The count is the same on every machine. When a change draws more or less often on purpose:

1. Take the new number from the error of the check, "typing in a file takes 48 frames, not 36".
2. Put it into `tests/frames.rs`.
3. Say in the pull request what the additional frames are for, or which ones are gone.

The scenarios run with reduced motion, so the cost of animations is not checked. How many frames the caret moves for after a typed character has its own test in `crates/editor/src/cursor_animation.rs`.

Valgrind doesn't run on Apple Silicon, so on a Mac only the checks of memory and frames work:

```sh
cargo test -p performance_checks --features bench-support --profile release-fast --test memory --test frames
```

Tests also fail on CI when something still holds a GPUI entity after the app has closed. To see where such a handle was created, run the test with:

```sh
GPUI_LEAK_DETECTION=1 LEAK_BACKTRACE=1 bash script/local-ci-tests -p <crate> <test name>
```

### Find weak tests

"Mutants" breaks the lines that a pull request changes in small ways, one at a time: it turns `<` into `<=`, removes a `!`, or lets a function return an empty value. Then it runs the tests that are closest to the change: those of the same module, and those that name the function or its type. If they still pass, the change "survived". The work is done by [cargo-mutants](https://mutants.rs).

It is a report, not a requirement. A survivor doesn't fail the pull request, and merging doesn't have to wait for it. A red job means that the tool itself didn't work or that the tests fail without any change; the annotation of the job says which of the two. Without a mutation, the tests have the same time limits as in the checks. With one, a test that took longer than 20 seconds gets three times its time, and every other test 60 seconds.

It starts when the checks of the latest commit of a pull request have passed, and its runs are listed under Actions → Mutants for the branch of the pull request. A commit that was replaced in the meantime is skipped. Pull requests from forks are not tested.

The report is in the summary of the run, under "Mutants report":

- Each row has the place, the change that survived, the result, and the kind of check that is missing. Add a test that fails with that change.
- "Missed by every test of" a crate is certain for that crate. "Not noticed by the closest tests" is a hint: another test might notice the change, but there was no time to run them all.
- Some survivors make no real difference, for example in code that only draws or logs. Ignore those.
- "Also used in …" means that crates which use the function, and might test it, were too expensive to run.
- The list at the end says what was not tested. The run takes about 15 minutes, on up to four machines, or two while other pull requests are being checked, so a large change only gets a sample. Small crates go first. The tests of `zed` alone take about five minutes, so only a few changes to it are tried.
- "Mutants tried" in the list of checks says how many changes were tried and how many survived. It is grey and says "not checked" when none was tried.

After another push, results of crates that are still the same are kept and the time goes to changes that were not tried yet.

[`script/ci-mutants`](../script/ci-mutants) chooses the changes. It leaves out code that is only for tests or for one operating system, because the tests run on Linux and the app on macOS.

To try one crate by hand, install `cargo-nextest` and `cargo-mutants` and commit or `git add` new files first:

```sh
cargo install --locked cargo-nextest cargo-mutants
script/ci-mutants local <crate>
script/ci-mutants local <crate> --file 'crates/<crate>/src/<file>.rs' --limit 20
```

The first form takes the lines that differ from `origin/main`, the second a whole file. Both work in a temporary copy, so you can go on editing. A small crate needs some seconds for each change, a large one a minute or more.

### Find code without tests

"Coverage" runs all tests once a week with [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) and records which lines they run. The summary of the run has:

- the functions that are the most dangerous to change. [cargo-crap](https://github.com/minikin/cargo-crap) scores them: the more branches a function has and the fewer of its lines run, the higher it is. The last column has the lines that never run;
- the files that change the most, from [hotspots](https://github.com/Stephen-Collins-tech/hotspots). A function on the first list in one of these files is the best place to start;
- how many functions of each crate the tests on Linux don't compile, almost always because they are only for macOS. Nothing is known about their tests.

To get the list for one crate from the newest report of `main`:

```sh
cargo install --locked cargo-crap
script/weak-spots <crate>
```

Code for tests and for other systems is left out in [`.cargo-crap.toml`](../.cargo-crap.toml).

A line that runs isn't always checked, which is what [mutants](#find-weak-tests) are for. To measure again, start the workflow under Actions → Coverage → Run workflow.

### Check the tests of a crate

Green tests can still be wrong: they check something else than their name says, or a situation that never happens. To go through the tests of one crate:

1. Run `script/weak-tests <crate>` (for the app: `script/weak-tests zed --bin flint`). It needs `cargo-mutants`, builds the crate a few times and runs its tests a few times more. It lists tests that
   - pass whichever of the functions they call is broken;
   - are ignored, so nothing runs them;
   - differ from many others only in their values and can be one table.
2. Read the tests and ask of each one:
   - Can the input happen? Keys come from [`parse_keystroke`](../crates/gpui_macos/src/events.rs), and a fake must answer like the real thing.
   - Does it expect what its name and the documentation say, or just what the code does today?
   - Would it fail? Look for state that was right before the action, assertions that are never reached, and background work that nobody waits for.
   - Does the app use the code?
3. Prove each suspicion before you change the test: break the code that the test is about, and see it pass. Then fix the test and see it fail with the same break.

A test on the list is only a suspicion. Some check that nothing happens or that something compiles, and are fine.

Three checks run with the ordinary tests and need no reading:

- `simulate_keystrokes` refuses keys that a Mac never sends, such as `cmd-shift-]`, which arrives as `cmd-}`. The shipped keymaps are checked in the same way.
- [`fake_fs_contract_tests.rs`](../crates/fs/tests/integration/fake_fs_contract_tests.rs) does the same things to the fake and to a real file system and compares the results.
- [`fake_git_contract_tests.rs`](../crates/fs/tests/integration/fake_git_contract_tests.rs) does it with the fake repository and Git. The fake doesn't move files when it stashes or resets, so test those with a real repository.

When you teach a fake something new, add it to these tests.

## Publish a build

On a Mac with `gh auth login` done and write access to the repository:

```sh
script/publish-mac
```

This takes the newest `main` and:

1. runs the tests that need macOS, except the ones that open windows and take the focus;
2. builds the app once, packs it into a DMG, and stops if the program inside doesn't come from this commit;
3. tests the app from that DMG: its signature, the programs inside it, and a [UI script](#check-the-interface-with-a-script) in the running app;
4. publishes the same DMG as the latest release, `vX.Y.Z`;
5. downloads that release again and checks that it is the tested DMG, that its program comes from this commit and that it passes the same test.

If step 5 fails, the release is already public. The script names it and prints the command that checks it again.

The number is `version` in `crates/zed/Cargo.toml`, and the tag is created with the release. If a test fails, nothing is published. If only the upload fails, run the script again: it publishes the DMG that was already tested, without another build.

The tests in step 1 have their own debug build, because Rust compiles unit tests into separate programs. They can't run inside the released app.

The build happens in a separate git worktree, `/Users/Shared/Flint-publish`, so your own checkout and its uncommitted changes don't matter. Set `FLINT_PUBLISH_WORKTREE` to use another folder outside your home directory.

`script/publish-mac --build-only` stops before publishing and prints where the DMG is. Running `script/publish-mac` afterwards publishes that DMG.

Each version is published once. Before the next release, raise `version` in `crates/zed/Cargo.toml`, update `Cargo.lock` and get both files into `main`:

```sh
cargo update --workspace --offline
```

Without a Mac, build in GitHub Actions:

```sh
gh workflow run build-macos.yml --ref main
```

The workflow takes the same steps as `script/publish-mac` and publishes the same release. Its last job, "Verify the published release", downloads the release and keeps screenshots of it in the `flint-release-screenshots-<attempt>` artifact. You can also start it under Actions → Build macOS → Run workflow. When GitHub has no Mac runner for 15 minutes, it gives the job up. Then start the same run again with `gh run rerun <run> --failed`.

With `--ref <branch>` it builds another branch without publishing it. Take the app from the `flint-macos-aarch64` artifact of the run, and the screenshots from `flint-macos-screenshots`. A branch gets both even when one of the macOS tests fails; from `main` nothing is published then.

### The signing certificate

macOS ties the permissions you give an app, such as App Management or access to folders, to the app's signature. Every Flint release is signed with the same self-signed certificate, "Flint Release Signing", so an update keeps them. An app signed without it (ad hoc) loses them each time it is replaced.

The certificate is not from Apple. It only proves that two builds come from the same place, and it does not have to be trusted on the Mac.

- GitHub Actions reads it from the repository secrets `FLINT_SIGNING_CERTIFICATE` (the `.p12` file in base64) and `FLINT_SIGNING_CERTIFICATE_PASSWORD`.
- On a Mac, `script/publish-mac` and `script/bundle-mac` take it from the keychain. To move it to another Mac, export "Flint Release Signing" from Keychain Access as a `.p12` file and open that file there.
- `script/bundle-mac` without the certificate signs ad hoc; with `-s` it stops instead.

Keep a copy of the certificate. A new one means a new value for `release_certificate_sha1` in `script/bundle-mac`, and everyone has to give the permissions again.

## Check the interface on Linux

`script/ui-check` starts the real app on Ubuntu, without a screen, and lets you or an agent use it by the names of its buttons. It needs no account: the project and the agent are made up.

```sh
script/ui-check start
script/ui-check tree
script/ui-check click 'button[name="Search everywhere"]'
script/ui-check screenshot --out search.png
script/ui-check stop
```

The tests in `script/ui-tests` use the app the same way. `script/ui-check test` builds the app and runs them. Finding elements, input and pictures come from [xa11y](https://xa11y.dev), the test runner is pytest. The skill `ui-check` in `.agents/skills` explains how to write a test.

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
