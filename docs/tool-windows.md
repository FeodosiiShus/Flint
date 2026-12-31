# Projects, search and tool windows

## Several projects in one window

One Flint window can hold several projects, each as a tab in the title bar. A Git worktree is a project of its own. Opening a folder adds a tab to the current window, whether you use File → Open…, Open Recent, `flint <folder>` or Finder. A tab shows a moving snake while an agent works in its folder. Projects in background tabs keep their editors and terminals running. Their [language servers stop](languages.md#memory) after a while and start again when you open the tab.

| Action                   | How                                 |
| ------------------------ | ----------------------------------- |
| Next or previous project | `` ⌥⌘` ``, `` ⇧⌥⌘` ``               |
| Close a project          | The × on its tab, or a middle click |
| Close all other projects | `⌥`-click the ×                     |
| Reorder                  | Drag the tab                        |
| Move to its own window   | Right-click the tab                 |

Flint restores all windows and projects after a restart.

To open projects in new windows instead, set Settings → General → Default Open Behavior to Open a New Window. For the `flint` command there is a separate setting:

```json
{
  "default_open_behavior": "new_window",
  "cli_default_open_behavior": "new_window"
}
```

A data folder belongs to one Flint copy. Starting Flint again with `--user-data-dir` naming the folder of a Flint that is already running ends at once, after printing that Flint is already running; the database stays with the running copy. A `cli` call with `--user-data-dir` instead hands its project to the running Flint on that folder and starts no copy of its own. With a data folder no Flint is using yet, the call starts its own Flint on it, beside any Flint running with another folder.

## Search Everywhere

Press `Shift` twice to search files, classes, symbols, actions and text in one popup.

| Key             | Opens   |
| --------------- | ------- |
| `Shift` `Shift` | All     |
| `⌘O`            | Classes |
| `⇧⌘O`, `⇧⌘N`    | Files   |
| `⌥⌘O`           | Symbols |
| `⇧⌘A`           | Actions |

- `Tab` and `⇧Tab` switch between the tabs of the popup and keep what you typed.
- In Files, `name:line` opens the file at that line.
- In Actions, `⌥Enter` changes the key of the selected action.
- `⌥⌘P` shows a preview.
- The tabs stand under the search field. A list that holds more than one kind of result has a label above each kind.
- "Include non-project items" adds ignored files and symbols from outside the project. `Shift` `Shift` on the All tab switches it.

Classes and Symbols come from the language server, so they stay empty for languages without one. Text finds at most 100 matches; its last row opens the full text search.

## Tool windows

Each side of the window shows one tool window at a time, and the tool windows of a side are tabs.

- The sidebar on the left has `Project` and `Changes`. On top of it is the search field, which opens Search Everywhere.
- The bottom side has `Terminal`, `Search`, `Problems`, `Git` and `Services`. It is closed when you open a project. `Tool windows` at the foot of the sidebar opens the tool window you used last, the first time the Terminal, and closes it again. The red number on the button counts the errors in the project.

| Tool window                                  | Key    |
| -------------------------------------------- | ------ |
| Project                                      | `⌘1`   |
| Terminal                                     | `⌥F12` |
| Search                                       | `⌘3`   |
| Problems (Project Diagnostics)               | `⌘6`   |
| [Git](git.md#the-git-tool-window)            | `⌘9`   |
| Services (Language Services)                 | `⌃⌘L`  |

Right-click a tab to move its window to another side or to hide its tab; the Changes window always stays on the left. At the right of the sidebar, `⋯` opens the menu of the shown window. Beside the Project tool window it shows with the other buttons, while the mouse is over the sidebar. A side on the right gets the same tabs. Right-click the empty part of the row to hide the side, and for what the window itself offers, such as a new terminal, splitting it or full size. `⋯` after the tabs appears when a tab is hidden or the tabs don't fit.

The tabs of a window itself, such as several terminals, File and Project, or Log and Console, follow the tool windows after a thin line. The buttons of the Project tool window show while the mouse is over the sidebar.

The bottom side opens under the editor, 304 px high until you drag its edge. It cannot be dragged below a usable height, and in a low window it shrinks while the window is low so the editor keeps its tabs and some lines; your chosen height comes back when the window grows again, even after a restart in between. In a window too low for both, the bottom side keeps a usable height and the editor gives way. The same goes for the sides: a chosen width comes back when the window grows again. In a window too narrow for every side and the editor together, the sides keep a usable width and the editor gives way. To let it run across the whole window, set:

```json
{
  "bottom_dock_layout": "full"
}
```

The other layouts are `contained` (the default), `left_aligned` and `right_aligned`. The sidebar is 260 px wide, which `project_panel.default_width` changes. The number of open terminals beside the `Terminal` tab is off; `"terminal": { "show_count_badge": true }` shows it.

### Terminal

`⌥F12` opens the Terminal tool window, and `⌘T` opens a terminal in the editor area. While you are in a terminal, `⌘T` adds another tab next to the current one.

If the folder of a terminal was deleted, for example a removed worktree, a restored or split terminal opens in the closest parent folder that still exists, and Flint tells you which one.

`⌘`-click opens a link; a plain click never does. To copy a link's address, right-click it and choose Copy Link. In a program that uses the mouse itself, hold `⇧` while you right-click.

"Open External Terminal" in the right-click menu of the row of tabs and in the command palette opens the project's folder in a window of [Ghostty](https://ghostty.org), or of the macOS Terminal app if Ghostty isn't in an Applications folder.

To make `⌘T`, `⌥F12` and Open in Terminal always open Ghostty, choose it in Settings → Terminal → Default Terminal, or:

```json
{
  "terminal": { "default_app": "ghostty" }
}
```

Flint looks for Ghostty when it starts. The built-in terminal is still there: `terminal panel: toggle focus` in the command palette opens it, and `⌘T` in it adds a tab.

### Search

`⇧⌘F` opens the Search tool window on its Text tab. It has the same tabs as Search Everywhere, but stays open while you go through the results. "Find in Folder…" in the Project tool window limits the search to one folder.

To replace text, or to search with a regular expression or file filters, use `pane: deploy search` from the command palette.

- A text result starts at the beginning of its line when the row has room, and shortens the start only to keep the match visible in a narrow row.
- A folder name in the exclude filter, such as `generated`, leaves out every folder with that name, however deep it is.
- With a regular expression, `$1` or `${name}` in the replacement stands for a group of the pattern: `$1rem` turns `10px` into `10rem` for the pattern `(\d+)px`. A reference to a group that the pattern doesn't have stays as you typed it. `$$` is always a dollar sign.
- Replacing skips matches whose text changed after the search, for example because an agent edited the file, and tells you how many it skipped. Search again to include the new text.
- If you change the query or a filter and then replace, Flint searches again first, so only files that match what you see are changed.

### Project Diagnostics

The File tab lists the problems of the current file, and the Project tab those of the whole project. The `Problems` tab shows the number of errors.

### Language Services

Lists the running [language servers](languages.md) with their status, version and memory use. You can restart or stop each one and open its logs.

### Project

Long names end in an ellipsis; hover one for the whole path, or set `"project_panel": { "scrollbar": { "horizontal_scroll": true } }` to scroll sideways. The name of the project stands above its files; click it to close or open the whole tree. The colour of a name says its state: changed, new, or ignored or excluded. An open folder stays plain, because its files show their own state; a closed one is coloured when something inside is new or changed. Errors and warnings are marked on files only; to mark their folders too, set `"project_panel": { "folder_diagnostics": true }`.

- The ⌖ button selects the current file in the tree. To do that automatically, set `"project_panel": { "auto_reveal_entries": true }`.
- Right-click a folder and choose Mark Directory As → Excluded to keep Flint from scanning, searching and checking it. Cancel Exclusion undoes it. `node_modules` is excluded by default through the `excluded_directories` setting, which takes more patterns.

### Changes

Lists the uncommitted files of the repository, with the number of added and removed lines. The letter in front of a name is its state: M modified, A added, D deleted, U untracked, ! conflicted. Only the last one or two folders are shown; hover a row to see the whole path. Click a row to open its diff.
