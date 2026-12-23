# Key dispatch

GPUI is made for working with the keyboard.

To make something available to the mouse, you render a button with a click handler. To make it available to the keyboard, you bind an _action_ in a _key context_.

## Actions

Actions are events like `MouseDown` or `KeyDown` that you define yourself. Most carry no data and are defined with a macro. The first argument is the namespace:

```rust
actions!(menu, [MoveUp, MoveDown]);
```

An action with data derives `Action`:

```rust
#[derive(Clone, PartialEq, serde::Deserialize, schemars::JsonSchema, Action)]
#[action(namespace = menu)]
struct Move {
    direction: Direction,
    select: bool,
}
```

## Handlers and key contexts

Handle an action with `on_action`, and name a part of the element tree with `key_context`:

```rust
impl Render for Menu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("menu")
            .on_action(cx.listener(|this, _: &MoveUp, window, cx| {
                // ...
            }))
            .on_action(cx.listener(|this, _: &MoveDown, window, cx| {
                // ...
            }))
    }
}
```

## Keymap

A keymap binds keys to actions inside a context. Actions are written as `namespace::Name`:

```json
{
  "context": "menu",
  "bindings": {
    "up": "menu::MoveUp",
    "down": "menu::MoveDown"
  }
}
```

For an action with data, give the data after the name:

```json
{
  "context": "menu",
  "bindings": {
    "up": ["menu::Move", { "direction": "up", "select": false }],
    "shift-up": ["menu::Move", { "direction": "up", "select": true }]
  }
}
```
