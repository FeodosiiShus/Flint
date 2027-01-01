# Custom lints

Lints for mistakes that Clippy doesn't know about, most of them specific to GPUI. They run on [dylint](https://github.com/trailofbits/dylint).

## Lints

| Lint                             | Flags                                                                                                              |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `async_block_without_await`      | An `async` block without an `.await`                                                                               |
| `blocking_io_on_foreground`      | Blocking I/O on the main thread                                                                                    |
| `disguised_indexing`             | A panic for a missing element that Clippy misses: `get(i).expect(..)`, `map[&key]`, `split_at`, `get_unchecked`    |
| `entity_update_in_render`        | Updating an entity inside `Render::render`                                                                         |
| `fixed_wait_in_test`             | A test that waits for a fixed time with `std::thread::sleep` or a real-clock `.timer(..)`                     |
| `lost_error`                   | An error thrown away with `.ok()`, `.ok()?`, `.unwrap_or(..)`, a match arm that ignores it, or `if let Ok(..)` without an `else` on a `Result` with an `io`, `serde_json`, `anyhow` or workspace error type |
| `map_lookup_then_insert`         | Looking up a key in a map or set and then inserting it, where `entry` or a plain `insert` needs one search         |
| `notify_in_render`               | `Context::notify()` inside `Render::render`                                                                        |
| `owned_string_into_shared`       | A string literal turned into a `String` first, on its way to a `SharedString`, `Arc<str>`, `Rc<str>` or `Cow<str>` |
| `shared_string_from_str_literal` | `SharedString::new` or `from` on a literal over 23 bytes, which is copied to the heap on every call                |
| `string_error`                   | `Result<_, String>` or `Result<_, &str>` in a function signature or a type alias                                        |
| `string_state`                   | A `status`, `state`, `kind`, `phase` or `mode` compared with a string literal                                            |
| `too_many_fields`                | A struct, tuple struct or enum variant with more than 10 fields                                                        |
| `too_many_methods`               | A type with more than 20 methods, or a trait with more than 10                                                         |
| `too_many_optional_fields`       | A struct, tuple struct or enum variant with more than 3 `Option` fields, aliases included                            |
| `too_many_parameters`            | A function, method, trait method or named closure with more than 3 parameters, GPUI contexts excluded               |
| `update_inside_own_update`       | An entity updated or read inside its own `update` closure on the same entity, which GPUI panics on                 |

## Install

```sh
cargo install --locked cargo-dylint@6.3.2 dylint-link@6.3.2
cd tooling/lints
rustup toolchain install
```

Use this version of dylint: newer ones need a newer Rust than the nightly pinned in `rust-toolchain.toml`.

## Run

From the repository root:

| What                    | Command                                                                |
| ----------------------- | ---------------------------------------------------------------------- |
| All lints on one crate  | `cargo dylint --all -- -p project_panel`                               |
| All lints on everything | `cargo dylint --all -- --workspace`                                    |
| One lint                | `tooling/lints/single-lint blocking_io_on_foreground -p project_panel` |
| The tests of the lints  | `cd tooling/lints && cargo test`                                       |

The first run builds the lints and takes a while. `script/clippy` also runs them after Clippy.

`single-lint` exists because `DYLINT_RUSTFLAGS` alone isn't enough: Cargo doesn't notice when it changes and repeats old results, and a silenced lint only comes back with `--force-warn`. The script cleans the crate and sets both.

In CI, the job "Dylint" checks every crate with [`script/lint-own-rules`](../../script/lint-own-rules), and any finding fails it. There are two exceptions. `entity_update_in_render` is left out, because some views update an entity in `render` on purpose. `disguised_indexing` and `lost_error` fail only for lines that the pull request adds or changes, and no attribute hides either of them there — except that `lost_error` does not fire in tests. Their names and fixes come from `tooling/fast-lints/src/code-rules.js`, which `script/lint-own-rules` reads through `bin/rule-arguments.js`. The tests of the lints run when something in this folder changed.

`too_many_fields`, `too_many_optional_fields`, `too_many_parameters`, `too_many_methods`, `lost_error` and `fixed_wait_in_test` are registered at `Allow`, like restriction lints: hundreds of existing types are over their limits, and old code throws errors away in hundreds of places, so a plain `cargo dylint --all` (for example from `script/clippy`, and with `--deny warnings`) would report old code the reader did not touch. They run only through the filtered path in `script/lint-own-rules`, which forces them on with `--force-warn` from `code-rules.js` and fails only for new or changed items — for `too_many_methods`, when a method was added to one of the type's inherent `impl` blocks, in any file; `tooling/lints/single-lint <lint>` forces one on the same way.
