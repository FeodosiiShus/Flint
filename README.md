> [!IMPORTANT]
> Remove this line to confirm you've reviewed this PR before submitting.

# Flint

Flint is a code editor for Macs with Apple Silicon. It is a personal fork of [Zed](https://github.com/zed-industries/zed) that looks and works like WebStorm: the same shortcuts, Git tools and window layout, on Zed's fast native editor.

It is made for one person's daily work and changes often. You are welcome to use it, but there is no support and no automatic update.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/FeodosiiShus/Flint/main/script/install.sh | sh
```

This puts the latest release into `/Applications`. To update, quit Flint and run the command again. The permissions you gave Flint in System Settings stay, except when you update from 1.27.0 or older: give them once more after that update.

<details>
<summary>Other ways to install</summary>

A certain version, by its release tag:

```sh
curl -fsSL https://raw.githubusercontent.com/FeodosiiShus/Flint/main/script/install.sh | FLINT_VERSION=vX.Y.Z sh
```

A DMG or a zip you have already downloaded, from a copy of this repository:

```sh
sh script/install.sh ~/Downloads/Flint-aarch64.dmg
```

Set `FLINT_INSTALL_DIR` to install into another folder.

Flint is not notarized by Apple, so macOS blocks a copy that you drag out of a downloaded DMG. The script takes care of that. To do it by hand:

```sh
xattr -dr com.apple.quarantine "/Applications/Flint.app"
```

</details>

## What's different from Zed

- **JetBrains shortcuts by default**, including `Shift` `Shift` to search everywhere.
- **Git like in WebStorm**: a branches popup, a log with a commit graph, and a three-pane window for merge conflicts.
- **Several projects in one window**, as tabs in the title bar.
- **Files save themselves** when you switch away or pause.
- **Find usages in a popup**, usage counts next to declarations, and a Markdown preview beside the text.
- **Coding agents in their own window.** Flint runs Claude Code, Codex, Kiro CLI or omp with your own account.
- **Its own look**: the Islands Dark design with the Eva Dark code colors, and a background image if you like.

Flint leaves out Zed's AI features, accounts and collaboration, remote development, the debugger, tasks, notebooks, Vim mode, the extension marketplace and the status bar.

> [!WARNING]
> In the Agents window, agents edit files and run commands without asking for approval. [Read this first](docs/agents.md#approvals).

## First steps

| Press           | To                                         |
| --------------- | ------------------------------------------ |
| `Shift` `Shift` | Find a file, class, symbol, action or text |
| `⇧⌘A`           | Find any command                           |
| `⌘,`            | Open Settings                              |
| `⌘K`            | Commit                                     |
| `⌘T`            | Open a terminal                            |
| `⌘I`            | Open the Agents window                     |

If you prefer other shortcuts, set `base_keymap` in `settings.json`.

## Guides

- [Editor](docs/editor.md): saving, find usages, hints, problems, Markdown
- [Projects, search and tool windows](docs/tool-windows.md)
- [Git](docs/git.md) and [merge conflicts](docs/merge-conflicts.md)
- [Languages](docs/languages.md): what works out of the box, linters, memory use
- [Coding agents](docs/agents.md)
- [Appearance](docs/appearance.md): background image, sizes, fonts, colors
- [Building and releasing Flint](docs/development.md)

## License

Flint is licensed under [GPL-3.0-or-later](LICENSE-GPL), with parts under [Apache-2.0](LICENSE-APACHE) where marked. It contains code and icons from Zed and from the IntelliJ Platform; see [third-party code](docs/third-party.md).

JetBrains, IntelliJ and WebStorm are trademarks of JetBrains s.r.o. Flint is not affiliated with JetBrains or Zed Industries.
