# Custom lints

Lints for mistakes that Clippy doesn't know about, most of them specific to GPUI. They run on [dylint](https://github.com/trailofbits/dylint).

## Lints

| Lint                             | Flags                                                                                                              |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `async_block_without_await`      | An `async` block without an `.await`                                                                               |
| `blocking_io_on_foreground`      | Blocking I/O on the main thread                                                                                    |
| `entity_update_in_render`        | Updating an entity inside `Render::render`                                                                         |
| `file_too_long`                  | A file with more than 1000 lines, or 1500 if it only has tests                                                     |
| `file_longer_than_expected`      | A file that grew although `expect(file_too_long, reason = "at most 2300 lines")` lets it be too long               |
| `map_lookup_then_insert`         | Looking up a key in a map or set and then inserting it, where `entry` or a plain `insert` needs one search         |
| `notify_in_render`               | `Context::notify()` inside `Render::render`                                                                        |
| `owned_string_into_shared`       | A string literal turned into a `String` first, on its way to a `SharedString`, `Arc<str>`, `Rc<str>` or `Cow<str>` |
| `shared_string_from_str_literal` | `SharedString::new` or `from` on a literal, where `SharedString::new_static` avoids a copy                         |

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

In CI, the `dylint` job of [`checks.yml`](../../.github/workflows/checks.yml) runs the lint tests and checks the `title_bar` crate with every lint except `entity_update_in_render`.
