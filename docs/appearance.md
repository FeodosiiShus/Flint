# Appearance

Flint looks like a JetBrains IDE with the Islands Dark theme, and uses the Eva Dark colors for code. Everything below can be changed in Settings (`⌘,`) or in `settings.json`.

## Background image

Flint can show a picture behind the whole window, and another one behind an editor without open files.

Choose one in Settings → Appearance → Background Image, or with `workspace: select background image` from the command palette. `workspace: clear background image` removes it.

```json
{
  "background_image": {
    "editor_and_tools": {
      "path": "~/Pictures/background.png",
      "opacity": 15,
      "fill": "scale",
      "anchor": "center"
    },
    "empty_frame": {
      "path": "~/Pictures/logo.png",
      "opacity": 30,
      "fill": "plain",
      "anchor": "bottom_right"
    }
  }
}
```

| Key                                | Values                                                                                                                                                      | Default    |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| `path`                             | A full path, or one that starts with `~/`. Empty turns the image off                                                                                        | `""`       |
| `opacity`                          | `0` to `100`                                                                                                                                                | `15`       |
| `fill`                             | `scale` covers the window, `plain` shows one copy at its own size, `tile` repeats it                                                                        | `"scale"`  |
| `anchor`                           | Which part stays in place: `center`, `top_left`, `top_center`, `top_right`, `center_left`, `center_right`, `bottom_left`, `bottom_center` or `bottom_right` | `"center"` |
| `flip_horizontal`, `flip_vertical` | Mirrors the image                                                                                                                                           | `false`    |

For one project only, put the same block into `.zed/settings.json` in the project. Its values replace yours one by one, so `"path": ""` turns the image off there.

PNG, JPEG, GIF, WebP, SVG and most other common formats work. Animated images show their first frame. Images from the web don't work.

## Bar and icon sizes

Each bar takes a `height` from 24 to 64 and an `icon_size` from 10 to 32. `null` keeps the default.

```json
{
  "title_bar": { "height": 44, "icon_size": 18 },
  "tab_bar": { "height": 44 },
  "toolbar": { "icon_size": 18 },
  "panel": { "height": 36 }
}
```

`toolbar` is the row above the editor, and `panel` is the header of a tool window. These keys work only in your own settings, not in a project's.

For a tighter layout everywhere, use:

```json
{
  "unstable.ui_density": "compact"
}
```

## Fonts

| Setting              | Default                                       |
| -------------------- | --------------------------------------------- |
| `ui_font_family`     | `"Inter"`. `".SystemUIFont"` is San Francisco |
| `ui_font_size`       | `15`. Most labels are drawn 2 px smaller      |
| `buffer_font_family` | JetBrains Mono                                |
| `buffer_font_size`   | `13`                                          |

## Colors

To change single colors, override them for the theme:

```json
{
  "theme_overrides": {
    "Eva Dark": {
      "background": "#26282c",
      "editor.background": "#191a1c",
      "text.accent": "#3871e1"
    }
  }
}
```

These are the default frame, editor and accent colors. The full list is in the `theme_overrides` block of the default settings, which `zed: open default settings` shows.

## Motion and transparency

Popups, menus and the window's bars are translucent. Popups, tool windows, sidebars and notifications move in and out briefly; the switch between the code window and the Agents window is instant. Flint follows two options in macOS System Settings → Accessibility → Display:

- **Reduce transparency** makes them opaque.
- **Reduce motion** turns off their animations. `"reduce_motion": "on"` or `"off"` overrides it for Flint.

## Title bar

```json
{
  "title_bar": {
    "show_search_button": true,
    "show_worktree_name": false,
    "show_branch_status_icon": false
  }
}
```

These show the Search Everywhere field, a button for worktrees, and the state of the repository in the branch icon.

## Windows that stop updating

A window that shows nothing new lets the processor rest, and wakes up when something changes. If a window stops updating until you move or resize it, keep all windows awake by starting Flint from a terminal like this, and please report the problem:

```sh
FLINT_DISPLAY_LINK_ALWAYS_ON=1 /Applications/Flint.app/Contents/MacOS/flint
```

This uses more battery.
