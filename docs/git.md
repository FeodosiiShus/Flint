# Git

The Git features work like WebStorm's. Conflicts have [their own page](merge-conflicts.md).

## Branches

Click the branch name at the right end of the title bar. From this popup you can:

- update the project, commit, push, and create a branch or a worktree;
- check out, merge, rebase, compare, rename or delete any branch or tag, from the menu next to it;
- type to filter branches, tags and actions;
- press `Space` to mark a branch as a favorite.

| Key in the popup | Action         |
| ---------------- | -------------- |
| `⌘T`             | Update Project |
| `⌘K`             | Commit         |
| `⇧⌘K`            | Push           |
| `⌥⌘N`            | New Branch     |

`⌘K` and `⇧⌘K` also work in the rest of the window. `⌘T` opens a terminal there.

`git: branch` in the command palette opens the same popup. Stashes have their own list, `git: view stash`.

## What Flint does with your changes

- **Files that aren't in Git**: checkout, merge, rebase, pull, cherry-pick, revert, reset and unstash never replace an untracked or ignored file, such as your own `.env`. Flint stops before anything changes and lists the files. Move or rename them, then repeat the operation.
- **Checkout and merge**: if your local changes are in the way, Flint offers to stash them, run the operation and bring them back.
- **Rebase and update**: Flint stashes local changes when it needs to, without asking, and restores them afterwards. If conflicts stop it, or the changes can't be restored, they stay in the stash and a notification links to it.
- **Updating a branch of another worktree**: a branch that another worktree has checked out is fast-forwarded there, together with its files. A branch with commits of its own is left as it is.
- **Unfinished merge, cherry-pick or revert**: Flint doesn't stash until you complete or abort it, because stashing would make Git forget it.
- **Merge without a commit**: if `branch.<name>.mergeOptions` contains `--no-commit`, Flint says that the merge isn't committed yet and keeps your stashed changes. Abort Merge brings them back; after a commit, restore them from the stash.
- **Stash**: `git: stash tracked` takes only the changes to files that are already in Git. New files that you staged stay staged and don't get into the stash.
- **Unstaging or restoring one hunk**: other staged changes in the file stay staged, also when the file no longer has them. Only staged lines that Git counts as one change with the hunk are unstaged together with it.
- **Editing and undoing in a diff tab**: what you type or restore in Uncommitted Changes, Unstaged Changes or a branch diff is saved like in a normal tab. A file that another program deleted or changed meanwhile is left alone. A file with unsaved changes stays in the tab, also when it no longer differs. In the same tab `⌘Z` brings back a restored hunk after it was saved, also when the file has left the tab; one Restore over several files is undone at once. Switching to another repository ends this for the files of the previous one.
- **Files with no changed lines**: a file whose only change is its line endings or its permissions still has a row in Uncommitted Changes, Unstaged Changes and a branch diff. The row says why it shows no lines ("Only line endings changed", or "No text changes" when only permissions changed). In Uncommitted Changes, Toggle Staged stages the whole file from that row (and unstages it again when everything is staged), and Restore brings the file back to HEAD, staged or not. In the other tabs Restore does not act on such a row; its Stage and Unstage buttons still stage or unstage the whole file from that row in Unstaged Changes and Staged Changes. A click on the file in the Changes list goes to its row and keeps it selected.
- **Switching branches**: Flint remembers which editors were open on each branch — which side of a split each tab was in, in which order, which tabs were pinned, and which tab was active — and puts them back when you return. An editor that is still open keeps its unsaved changes and undo history as it moves to its side; a file open in two sides stays in both. A file that is no longer on disk is left closed and named in the notice, and a side without tabs disappears. Tabs that are not files, such as Uncommitted Changes, stay open in their side. The notice stays until you close it if the restore closed a tab that no saved set has, so Rollback can still bring it back, sides and pins included. Checking out a commit from the Git log offers to stash local changes that would be overwritten. `"git": { "restore_workspace_on_branch_switch": false }` turns that off.
- **Switching branches outside Flint**: if the branch changes in a terminal, Flint saves the editors, sides included, under the branch that was left and leaves the tabs as they are. When you return to that branch in Flint, the saved sides are open again.
- **Deleting a branch**: a local branch or a tag is deleted without a question, and the notification has a Restore link. That notification stays until you close it or use one of its links other than View Commits. Deleting a remote branch asks first.

## Protected branches

`main` and `master` can't be force-pushed or deleted on the remote. To protect others, list regular expressions for their names:

```json
{
  "git": { "protected_branches": ["main", "release/.*"] }
}
```

## Commit and push

`⌘K` opens the commit window. It lists all the files the commit will contain, each with its state (`M` modified, `A` added, `D` deleted): staged changes when you staged something, otherwise all changes to tracked files, with untracked files left out and counted. In a small window the list scrolls; the buttons stay visible. The menu behind the gear has Amend, Signoff and Skip Hooks. **Commit and Push…** does both.

In a folder that isn't in a Git repository, the commit window says so and offers **Initialize Repository** instead of the message field. In a small window that offer scrolls, like the file list.

If a commit fails, for example because of a hook, Flint keeps your message and shows the output. What was staged stays as it was.

Lines of the message that start with `#` are kept, unless the message comes from a commit template or from Git's own merge message.

If the remote has commits that you don't, Flint offers to merge or rebase and then pushes again.

## Worktrees

A worktree is a second folder with another branch of the same repository checked out. New Worktree… in the branches popup creates one and opens it as a [project tab](tool-windows.md#several-projects-in-one-window). `⌘Enter` opens it in a new window.

By default the folder goes into `../worktrees` next to the repository. `git.worktree_directory` changes that, and the dialog remembers the last place you chose for each repository.

The **Git: Worktree** picker also lists, opens and deletes worktrees. Creating one right away with `⌘Enter` (**Create Now**) makes no branch: the worktree starts with a detached HEAD, and the row shows its folder. Deleting a worktree closes the project that shows it. A locked worktree (`git worktree lock`) is not deleted, and Flint shows the reason; unlock it first.

## The Git tool window

`⌘9` opens it.

- **Log** shows the commit graph with branches on the left and the files and details of the selected commit on the right. Filter by text, branch, user, date or path. Right-click a commit to cherry-pick, revert, check out, tag, reset or compare it. The + button opens another log with its own filters.
- **Console** shows the Git commands Flint ran and what they printed. Look here when something fails.

The log and the [Agents window](agents.md) also follow what you do with Git outside Flint, for example in another app's terminal: a checkout, a new or deleted branch or worktree, a commit, a reset or a fetch.

| Key in the log | Action                      |
| -------------- | --------------------------- |
| `⌘L`           | Filter by text              |
| `⌘F`           | Go to a hash, branch or tag |
| `⌘D`           | Show the diff               |
| `⌘R`           | Refresh                     |
| `⌥⇧⌘C`         | Copy the hash               |

## Limits

- An operation on a branch runs in one repository at a time. Fetch covers all repositories of the project.
- The log has no interactive rebase, squash, fixup or editing of old commit messages, and can't create patches.
- Changed lines are found the way `git diff --diff-algorithm=histogram` finds them, and the numbers of added and removed lines use the same rules. Plain `git diff` can group the same change differently.
- A renamed file is shown as one deleted and one added file.
- Closed notifications can't be opened again.
