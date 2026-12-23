# Icons

## Add an icon

1. Put the SVG file into `assets/icons`, with a `snake_case` name.
2. Add the same name in `PascalCase` to `IconName` in `crates/icons/src/icons.rs`.
3. If the icon comes from someone else, keep its copyright header and list it in [`docs/third-party.md`](../../docs/third-party.md).

## Guidelines

- Use a 16×16 view box and keep the drawing inside the middle 12×12 as far as it stays readable.
- Draw outlines with a 1.2 px stroke.
- If an icon has two variants, call them `filled` and `outlined`.
- An icon for one feature can start with the feature's name, such as `ToolWeb` or `DebugStepInto`.
- Avoid clipping masks and other complex layers. [SVGOMG](https://jakearchibald.github.io/svgomg/) helps to clean up a file.

Most icons come from the [IntelliJ Platform](../../docs/third-party.md) or from [Lucide](https://lucide.dev/).
