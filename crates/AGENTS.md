# Rust code

The traps that break the app or hide errors are in the root `AGENTS.md`. Before you change anything the user sees in the Agents window, read `crates/agents_window/AGENTS.md`: its design was approved by the user.

- Comment only to explain a non-obvious "why". No comments that summarize or organize the code.
- Give each logical component its own file, within the limits in the root `AGENTS.md`. Don't split one component into many tiny files.
- Don't panic: propagate errors with `?` instead of `unwrap()`, and take care with indexing that can go out of bounds.
- Name modules `src/some_module.rs`, never `mod.rs`. In a new crate set `[lib] path = "src/crate_name.rs"` in `Cargo.toml` instead of using `lib.rs`.
- Use full words in names (`queue`, not `q`).
- Match enums that belong to this workspace exhaustively, without `_ =>`, so that a new variant fails to compile where it is used.

# GPUI

- Use weak handles where two entities would otherwise keep each other alive.
- Rendering and entity updates block the foreground thread. Move slow work to `cx.background_spawn(...)` and apply its result from `cx.spawn(...)`.
- Call `cx.notify()` after changing state that affects rendering.
- Doc comments on actions are shown to the user.

# What the user sees

Buttons, fields, menus, rows, dialogs, notifications, spinners and glass come from `crates/ui`. Read `crates/ui/AGENTS.md` before you draw one, change one or add one: it says where the design and its pictures are.
