# terminal_view

Shows terminals in Flint. The terminal itself lives in the `terminal` crate.

| Crate           | Responsible for                                                                                                                         |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `terminal`      | The process, its pty and the Alacritty backend, and turning keys, colors and mouse events into what a terminal expects (`src/mappings`) |
| `terminal_view` | Drawing (`terminal_element.rs`), the view in a tab (`terminal_view.rs`) and the tool window (`terminal_panel.rs`)                       |

`terminal` exposes its own types for content, cells, modes, ranges and search matches. Use those here instead of importing Alacritty types, so that the backend can change without touching the interface.

## Starting a terminal

Opening a pty can fail, and a GPUI entity can't fail while it is being created. That is why there are two steps: `TerminalBuilder::new()` does the part that can fail, and `TerminalBuilder::subscribe(cx)` turns the result into an entity. If the first step fails, the terminal panel shows an error view instead.

## Input

Keys reach the terminal in one of four ways:

1. Keys with a terminal meaning, such as `ctrl-a` or the function keys, go through `Terminal::try_keystroke()`.
2. Keys that GPUI binds globally arrive as actions. They are turned back into keystrokes and go through `try_keystroke()` too.
3. Everything else goes to the input method first and comes back as text through `replace_text_in_range()` in `terminal_element.rs`.
4. Pasted text has its own path.

So `try_keystroke()` is for keys that need translating, and `Terminal::input()` for text that is written as it is.
