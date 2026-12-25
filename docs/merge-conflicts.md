# Merge conflicts

Flint resolves conflicts in two steps, like WebStorm. The Conflicts dialog lists the files, and each file opens in a three-pane Merge Revisions window.

## Open the Conflicts dialog

The dialog opens by itself when a merge, update, rebase, cherry-pick, revert or stash leaves conflicts, and when Flint can't restore the changes it stashed for a checkout.

For conflicts you made on the command line, run `merge tool: resolve conflicts` from the command palette. A file with conflicts also shows a banner with a "Resolve conflicts…" link that opens that file directly.

During a rebase, "Yours" is still your own commit, although Git itself swaps the sides.

## Resolve files

- **Resolve Manually**, or a double-click, opens the Merge Revisions window.
- **Accept** in the Yours or Theirs column takes that whole side for one file. For several files, select them and use the right-click menu.
- **Resolve All Simple Conflicts** (the wand) resolves whatever needs no decision, in every file.
- **Revert Conflict Resolution** in the right-click menu brings the conflict back.

If you already edited a conflicted file yourself, Flint asks before any of this replaces your edits. One question covers all the files: `Enter` discards the edits, `Esc` keeps them. The banner's Merge Revisions window asks as well. Files that aren't text are replaced without this question.

Files that aren't text can only be accepted from one side.

Accepting a side writes the file at once. The files are staged when the dialog closes. If you edit a resolved file before that, your version is kept and staged.

## Close the dialog

**Accept and Finish** is available when every file is resolved. What it does next depends on what caused the conflicts:

| Operation                                   | What happens                                                                     |
| ------------------------------------------- | -------------------------------------------------------------------------------- |
| Merge, or update by merge                   | The merge is committed                                                           |
| Rebase, or update by rebase                 | The rebase continues, and the dialog comes back if the next commit has conflicts |
| Cherry-pick, revert                         | The commit window opens with the message filled in                               |
| Stash, restoring changes after a checkout   | Nothing more to do                                                               |
| Opened with `merge tool: resolve conflicts` | The files are only staged. Commit the merge or continue the rebase yourself      |

If you were writing a commit message before a cherry-pick or revert, it comes back when that commit window closes.

**Close** stages the resolved files. If a file is only partly resolved, Flint asks first and then puts the original conflict back. `Esc`, `⌘W` and the window's close button don't ask, and leave the partial result you saved in the file.

If conflicts remain, a notification with a Resolve… link brings you back. After opening the dialog from the command palette there is no such notification.

## The Merge Revisions window

Your version is on the left, theirs is on the right, and the result is in the middle. You can edit the result.

- Click the arrows to take a change, or the cross to ignore it. The wand resolves a simple conflict.
- `Ctrl`-click an arrow to take that side and ignore the other. `Ctrl`-click a cross to ignore the whole conflict.
- "Apply non-conflicting changes" in the toolbar takes everything that doesn't conflict, from the left, the right or both.
- The gear menu has whitespace, highlighting, scrolling and appearance options.
- **Apply Changes** saves the result. **Save and Close** keeps a partial result, so you can come back to it. **Accept Left** and **Accept Right** take a whole side.

To apply all non-conflicting changes as soon as the window opens, turn on Settings → Version Control → Merge → Automatically Apply Non-Conflicting Changes, or add this to `settings.json`:

```json
{
  "git": { "merge_tool": { "auto_apply_non_conflicting": true } }
}
```

## Keys

In the Merge Revisions window:

| Key         | Action                         |
| ----------- | ------------------------------ |
| `F7`, `⇧F7` | Next or previous difference    |
| `⌃⌘→`       | Take the change from the left  |
| `⌃⌘←`       | Take the change from the right |
| `⌃⇧Tab`     | Move to the opposite pane      |
| `⌘Enter`    | Apply Changes                  |

In the Conflicts dialog, type to find a file by name, select with `⇧↑`, `⇧↓` and `⌘A`, and press `Enter` for the default button.

The other actions of the window have no keys. Add your own in `keymap.json` with the context `MergeView`, for example for `merge_tool::NextConflict`.

## Limits

- Files that aren't UTF-8 can't be merged by hand.
- There are no language server features inside the merge panes.
- The merge panes have no Compare with Clipboard and no window for comparing two of the three versions.
