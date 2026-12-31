# Editor

The editor is set up to feel like WebStorm: the JetBrains keymap is the default, and files save themselves.

## Saving

There is no need to press `⌘S`. Flint saves a file half a second after your last edit. If you switch to another app or move to the terminal sooner, it saves all modified files right away. Flint saves before commits and branch operations too. Closing a tab saves that file.

A tab has no mark for unsaved changes while its file is about to be saved like this. The mark appears when the file isn't saved by itself: it has no name yet, was deleted or changed by another program, couldn't be saved, or saving takes longer than two seconds.

Files aren't formatted while you type. Flint formats the open files you edited when you switch to another app, when you move to the terminal, and after 15 seconds without a key press or click. It leaves files alone that you didn't edit or that another program changed after they were saved. `⌘S` saves and formats right away. If you close a tab before any of that, the file stays as it was last saved.

A save you didn't ask for, on idle or when you switch away, keeps the space you just typed at the end of a line, so your next word doesn't stick to the previous one. `⌘S` removes it. A caret at the end of a file stays behind your text when the final newline is added. The space isn't kept if the formatter rewrites or removes the caret's line, if text is selected, or in views that show several files together. Once the caret has left the line, the space goes with the next save that formats the file: after your next edit, or with `⌘S`.

Untitled, conflicted, deleted and read-only files are left alone. This also holds in the diff tabs, where edits and restored hunks are saved like anywhere else (see [Git](git.md)).

If another program, such as an agent, changed a file while you have unsaved edits in it, Flint doesn't overwrite the file. Your text stays in the editor, and `⌘S` asks which version to keep. A program that writes the same text again doesn't cause that question.

A file that another program empties is shown as empty after a second, because many commands empty a file just before they write it.

If a file's encoding can't hold a character you typed, Flint doesn't save the file and names the character. Your text stays in the editor. Run `encoding selector: toggle` from the command palette, choose an encoding that can hold it, such as UTF-8, and save again.

If another program rewrites an open file in another encoding, Flint reads it in the new one.

```json
{
  "autosave": { "after_delay": { "milliseconds": 500 } },
  "autosave_when_idle": { "enabled": true, "seconds": 15 }
}
```

When another program, such as a coding agent, changes a file while it has edits that are not saved yet, a strip above the text says so, and autosave stops for this file until you choose:

- **Keep Mine** saves your text over the other one.
- **Load from Disk** shows the other text. **Restore My Edits** or `⌘Z` brings yours back.
- **Show Difference** opens both side by side.

When another program removes something you typed and had saved, the same strip offers **Restore My Edits**. If the file is in a tab that you don't see, a notification tells you as well, and **Show File** leads to the strip. After you closed the tab, the notification also has **Restore My Edits**. This holds for 10 minutes after your last save. Restoring puts your edits back next to the newer changes. If both changed the same or neighbouring lines, or you have closed the file since, the file is left as it is and your version of it opens in a new, unsaved tab to copy from.

Flint says nothing after its own git commands, after a checkpoint restore in the Agents window, and for edits that are already committed. The limits: files over 1 MB, edits of whitespace only, and a file written while its tab is closed, or one reopened after a restart are not covered, and a git command in a terminal can't be told apart from an agent. A git command from Flint that writes files ends this for all open files until you save again.

Change `milliseconds` for a shorter or longer pause. `autosave` can also be:

- `"on_window_change"`: save only when you switch to another app or to the terminal.
- `"on_focus_change"`: the same, and also when you leave a file.
- `"off"`: don't save after edits or when you switch.

Formatting follows `format_on_save`. The idle save is separate and takes 1 to 300 seconds.

## Copies of what you save {#file-history}

Flint keeps a copy of each file you save, as it was before your edit and after it, compressed, in `~/Library/Application Support/Flint/edit-history`. Only you can read the folder. There is no way yet to browse or restore these copies from Flint.

Copies are kept for 5 days, up to 200 MB in all. The oldest go first, and copies that another program wrote over go after the others. The newest copy of every file is never removed, also after 5 days, so the folder can grow past 200 MB.

Files that match `private_files` are never copied; copies made before a file matched stay until they expire, and the newest one stays. In the Settings window this is **Editor → Auto Save → Keep File History**. To keep no copies at all, which also removes the existing ones:

```json [settings]
{
  "keep_file_history": false
}
```

## Quitting and restarting

Flint reopens the windows, projects and tabs you had open, and keeps unsaved edits and untitled files without asking. It asks only about files it couldn't show you again:

- untitled files in a window without a project, if you close just that window or set `restore_on_startup` to something other than `"last_session"`
- unsaved files in a window whose project is also open in another window, if you close just that window
- all unsaved files, if Flint can't open the file it stores them in

A file you saved that is no longer on disk, with no unsaved edits, is not reopened, and a message names it.

If a file changed on disk while Flint was closed, your unsaved edits come back and `⌘S` asks which version to keep. If the file can't be opened any more, your edits come back in a tab named after it, and a message says why. `⌘S` then asks where to save them. If you leave them there, they return to the file as soon as Flint starts and can open it again.

If the file where Flint keeps your unsaved edits is damaged, Flint starts a new one and tells you where it put the old one.

## Find usages

Show Usages lists the places a symbol is used, in a popup next to it. It needs a [language server](languages.md).

| To open it        |                                                       |
| ----------------- | ----------------------------------------------------- |
| `⌥⌘F7`            | On any symbol                                         |
| `⌘B` or `⌘`-click | On a declaration. Elsewhere they go to the definition |
| Click "3 usages"  | On the hint at the end of a declaration's line        |

On an empty line or a keyword, `⌘B` says that there is no declaration to go to. (If the file has not been parsed yet, `⌘B` may still look for usages on a keyword.) In TypeScript and Rust it does the same on a word inside a string or a comment, on `true` and on a number. In other languages it may still look for usages there.

In the popup:

- Type to search the results. `Enter` opens one.
- Filter by read access (`⌃R`), write access (`⌃W`), imports (`⌃I`) and comments.
- Choose the scope: Project Files, All Places, Open Files or Current File. `⌥⌘F7` again searches All Places.
- `⌥F7` opens the results in a tab.
- `⌥⇧⌘F7` opens the Find Usages dialog.

Flint remembers the filters, the scope and the popup's size. If a symbol has one usage, Flint goes straight to it.

`⌥F7` in the editor opens all usages in a tab right away.

`⇧F6` renames the symbol at the caret in place. If the new name isn't valid in the language, or the language server refuses it, Flint says so, nothing changes, and the field stays open with what you typed. Correct the name or press `Escape`.

## Completion

Each suggestion starts with a letter for its kind, such as a function, a field or a module, in the colour your theme gives that kind. `"completion_menu_item_kind": "off"` hides the letters.

## Hints in the code

- **Usages and implementations**: "3 usages" after a declaration. `code_lens` turns these hints off.
- **Author**: who wrote most of a declaration, from Git. Click it to see blame for the file.
- **Parameter names and types**: for TypeScript and JavaScript, parameter names appear only for literal arguments. To see them everywhere, set `parameterNames.enabled` to `"all"`, separately for each language:

```json
{
  "lsp": {
    "tsgo": {
      "settings": {
        "typescript": { "inlayHints": { "parameterNames": { "enabled": "all" } } },
        "javascript": { "inlayHints": { "parameterNames": { "enabled": "all" } } }
      }
    }
  }
}
```

## Problems in a file

The top right corner of the editor counts errors, warnings and weak warnings, or shows a green check.

- `F2` and `⇧F2` go to the next and previous problem. They visit errors first, and warnings only when no errors are left.
- Point at the counts for buttons that go to the previous and next problem.
- Click the counts to list the problems in the [Project Diagnostics](tool-windows.md#project-diagnostics) tool window.
- Point at the counts to choose what this editor highlights: all problems, only errors, or nothing.

`"show_inspection_widget": false` hides the counter.

## Markdown

A Markdown file opens with its preview beside the text. Three buttons at the right end of the tab bar switch between the editor, both, and the preview. Click the middle one again to put the preview below the text. Flint uses your last choice for the next file.

The preview follows the editor as you type and scroll. Links, images and task list checkboxes work in it. Scrolling the preview doesn't move the editor.

The preview reads like a page: the text stays in a column of limited width in the middle of a wide
tab, on a surface of its own, so that a background picture shows beside it and not behind the text.

## Links

What a link does, whether in a Markdown preview, the terminal, an agent's answer, a commit
message, a diagnostic or a file you edit, depends on the kind of address:

| Address | What happens |
| --- | --- |
| `http`, `https`, `mailto`, `tel` | Opens at once. In an agent's answer you are first asked to open or copy it. |
| `file` and paths | Opens the file. A program, script or installer is shown in its folder instead. If the file is not there, or a relative path is not in the project, Flint shows a message naming it instead of asking the system to open it. |
| `smb`, `afp`, `ftp`, `ssh`, `nfs`, `shortcuts`, `applescript`, `vscode`, `zed`, `flint` and others that connect somewhere or run something | Can only be copied. |
| Any other kind | Flint shows the address and asks before it opens it. |

## Images and videos

Images and videos open in a tab.

| Kind   | Formats                                                                                                    |
| ------ | ---------------------------------------------------------------------------------------------------------- |
| Images | PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, TGA, DDS, QOI, PNM, HDR, EXR, Farbfeld                               |
| Videos | WebM, MKV, MP4, M4V, MOV, QT, 3GP, 3G2, AVI, WMV, ASF, FLV, F4V, OGV, OGM, MPEG, VOB, M2TS, all with sound |

AVIF, HEIC and JPEG XL images don't open. Videos with AV1 inside don't play in WebM and MKV files; VP8, VP9, H.264 and HEVC do.

## Gutter, guides and scrollbar

Breakpoints and run buttons stand before the line numbers, fold arrows after them.

The Folding menu of a code block collapses and expands it and everything around it. With the JetBrains keymap, `⇧⌘-` collapses all blocks, `⌥⌘-` collapses recursively, `⌥⌘=` expands recursively and `⌘+` expands; Expand All has no shortcut, because `⇧⌘=` arrives as `⌘+`, which already expands, and `⌘=` keeps making the font larger.

Indent guides are off. `"indent_guides": { "enabled": true }` shows them.

The scrollbar shows the way macOS is set to show scroll bars, so it is usually there only while you scroll. `"scrollbar": { "show": "auto" }` keeps it on screen while it has something to mark, such as problems or changes.

## Breadcrumbs

The line at the bottom of the editor shows which class and function the caret is in. Click it for the outline of the file, or right-click it to copy the file's path.

```json
{
  "toolbar": {
    "breadcrumbs": true,
    "breadcrumbs_placement": "bottom",
    "breadcrumbs_file_path": false
  }
}
```

`"breadcrumbs_placement": "top"` moves it above the editor. Clicking one crumb doesn't jump to it.

## Tabs

- A tab shows its close button when it is open or the mouse is over it, in a place of its own beside the name. A dot marks unsaved changes, and a pin a pinned tab. The name of a preview tab is in italics.
- When tabs don't fit, a ˅ button lists the hidden ones.
- The ⋮ button and the right-click menu of a tab have the actions for closing, splitting and pinning.
- Test files, such as `a.spec.ts` or anything in `__tests__`, have a green tab. `"tabs": { "file_colors": false }` turns that off.

## Other defaults you may want to change

| Setting                       | Default             | What it does                                                                       |
| ----------------------------- | ------------------- | ---------------------------------------------------------------------------------- |
| `buffer_font_features`        | `{ "calt": false }` | Ligatures are off                                                                  |
| `preferred_line_length`       | `120`               | Where the right margin is drawn. `max_line_length` in `.editorconfig` overrides it |
| `show_wrap_guides`            | `true`              | Shows the right margin                                                             |
| `colorize_brackets`           | `false`             | Rainbow brackets                                                                   |
| `hover_popover_enabled`       | `false`             | Shows documentation, and the tooltips of hints, when you point at code             |
| `inlay_hints.show_background` | `true`              | Draws hints as pills                                                               |
