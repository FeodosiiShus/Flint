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

`toolbar` is the row above the editor, and `panel` is the row of tool window tabs. These keys work only in your own settings, not in a project's.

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

The window's bars are translucent. On macOS, popups, menus, dialogs and notifications are translucent over a blurred backdrop in dark and light themes; on Linux they are translucent in light themes and solid in dark themes. Tooltips are opaque. Menus with their submenus and side explanations, popups, dialogs and tooltips fade in briefly, as do the outline of a focused text field, the search and replace rows and the error under a field; tool windows, sidebars and notifications move in and out. A tool window you switch to on the same side fades in, except the terminal; the code next to a moving panel takes its new width once. Typing and clicking work at once, and what opens as you type, such as completions of the code editor and suggestions in the Agents window, appears without motion; the switch between the code window and the Agents window is instant. Groups of toggle buttons fade to the one you pick, switches and checkboxes move to their new state, and disclosure arrows turn; rows of lists and menus stay instant. In dialogs, the title bar, the headers of tool windows, the sidebar of the Agents window and Settings, the highlight under the pointer fades in; elsewhere it shows at once. Flint follows two options in macOS System Settings → Accessibility → Display:

- **Reduce transparency** makes them opaque.
- **Reduce motion** turns off their animations. `"reduce_motion": "on"` or `"off"` overrides it for Flint.

## Sidebar and tool windows

The window has no icon bars: the tool windows of each side are tabs. The sidebar lies on the frame and is 260 px wide, the bottom side is closed when you open a project. [Tool windows](tool-windows.md#tool-windows) says how to open them, move them and change where the bottom side lies.

## Title bar

From left to right: the button that shows or hides the sidebar, a tab for each project of the window, and the branch with the numbers of incoming and outgoing commits, or `Version Control` in a folder without Git. While the sidebar is hidden, buttons for Search Everywhere and the tool windows stand beside the first one.

```json
{
  "title_bar": {
    "show_search_button": true,
    "show_worktree_name": false,
    "show_branch_status_icon": false
  }
}
```

These show Search Everywhere (in the sidebar, or as a button in the title bar while the sidebar is hidden), a button for worktrees, and the state of the repository in the branch icon.
