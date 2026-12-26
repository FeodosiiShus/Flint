---
name: lint-creator
description: >-
  Add, change, debug or test a custom dylint lint in `tooling/lints`. Use when
  the user wants the compiler or CI to catch a code pattern automatically ("make
  a lint for", "forbid", "flag every place that"), when a dylint UI test or a
  `.stderr` file fails, or when an existing lint reports too much or too little.
---

# Custom lints

First check whether [Clippy](https://rust-lang.github.io/rust-clippy/master/) already has the lint. If so, stop and tell the user: enabling it in `[workspace.lints.clippy]` is better than maintaining our own.

`tooling/lints` is not part of the workspace and has its own pinned nightly, so run its commands from inside that folder.

## Write the lint

1. Create `src/<lint_name>.rs`. Start from `src/notify_in_render.rs`: `declare_lint!` with "What it does" and "Why is this bad?", `impl_lint_pass!`, and a `LateLintPass` that returns early. Some lints in `src/lib.rs` are older and do it differently; don't copy those.
2. In `src/lib.rs`, declare the module and register the lint **twice**: in the `lint_store.register_lints(&[...])` list and with `register_late_pass`. It needs both.
3. Skip code from macros: `expr.span.from_expansion()`.
4. For GPUI checks use `is_directly_in_render_method` and `is_gpui_context` from `src/render_helpers.rs`.
5. Report with `span_lint` and one sentence that says what is wrong. Don't suggest a fix and don't use `Applicability::MachineApplicable`: the right fix depends on the code around it.

## Test it

Every new lint needs `ui/<lint_name>.rs` and `ui/<lint_name>.stderr`. Put the code that must be reported first, then code that looks similar but is fine. The second half is what keeps the lint from annoying people; a case passes there by not appearing in the `.stderr` file.

```rust
// ==================== SHOULD FIRE ====================

// ================== SHOULD NOT FIRE ==================
```

- For GPUI types use the fake `gpui` crate in `test_fixture/`, and add what is missing there. Don't depend on the real one.
- The tests run in the pull request's "Dylint" job. When you need new `.stderr` files, run them here with `cd tooling/lints && cargo test`.
- To update a `.stderr` file, copy the file named after `Actual stderr saved to` in the test output over it, and read the difference. No environment variable does this for you.

## Finish

1. Run it on real code: `tooling/lints/single-lint <lint_name> -p <crate>`, or without `-p` on everything. Look at the reports. False positives belong in the "should not fire" half.
2. Add the lint to the table in `tooling/lints/README.md`.
3. CI denies lints by name in the `dylint` job of `.github/workflows/run-checks.yml`. If the lint should block pull requests, add `-D <lint_name>` there once `title_bar` is clean.
