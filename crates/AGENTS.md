# Rust code

- Comment only to explain a non-obvious "why". No comments that summarize or organize the code.
- Add to existing files unless you are writing a new logical component. Avoid many small files.
- Don't panic: propagate errors with `?` instead of `unwrap()`, and take care with indexing that can go out of bounds.
- Never discard an error with `let _ =`. Propagate it, handle it, or use `.log_err()` when it can be ignored but should be visible. Errors of async operations must reach the UI, so that the user sees what went wrong.
- Name modules `src/some_module.rs`, never `mod.rs`. In a new crate set `[lib] path = "src/crate_name.rs"` in `Cargo.toml` instead of using `lib.rs`.
- Use full words in names (`queue`, not `q`).
- Match enums that belong to this workspace exhaustively, without `_ =>`, so that a new variant fails to compile where it is used.

# GPUI

- Inside `entity.update(cx, |this, cx| ...)` use the inner `cx`. Updating an entity that is already being updated panics.
- Use weak handles where two entities would otherwise keep each other alive.
- A dropped `Task` is cancelled. Await it, store it in a field, or call `.detach()` or `.detach_and_log_err(cx)`.
- A dropped `Subscription` unsubscribes. Store it, usually in `_subscriptions: Vec<Subscription>`.
- Rendering and entity updates block the foreground thread. Move slow work to `cx.background_spawn(...)` and apply its result from `cx.spawn(...)`.
- Call `cx.notify()` after changing state that affects rendering.
- Doc comments on actions are shown to the user.
