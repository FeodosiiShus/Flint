# Languages

Flint highlights many languages. Completion, navigation and problems come from language servers, which Flint downloads and starts when a project needs them.

## What works without setup

| Language               | Server                                  | Starts when                                                                                  |
| ---------------------- | --------------------------------------- | -------------------------------------------------------------------------------------------- |
| TypeScript, JavaScript | `tsgo`, or `vtsls` for older TypeScript | You open a file                                                                              |
| Rust                   | `rust-analyzer`                         | You open a file                                                                              |
| JSON, YAML             | Built in                                | You open a file                                                                              |
| Python                 | `basedpyright`                          | The project's root has a Python project file, such as `pyproject.toml` or `requirements.txt` |
| Java                   | `jdtls`                                 | The project has a Maven or Gradle build file                                                 |
| C#                     | Roslyn                                  | The project has a `.sln`, `.slnx` or `.csproj`                                               |
| ESLint                 | `eslint`                                | ESLint is configured and installed in the project                                            |
| oxlint                 | `oxlint`                                | oxlint is installed, and configured or listed as a dependency                                |
| Biome                  | `biome`                                 | Biome is configured or listed as a dependency                                                |

Biome also checks Svelte and GraphQL files, and ESLint and oxlint check Svelte files. Apart from that, the languages in [Highlighting only](#highlighting-only) have no server unless an extension brings one.

Servers are downloaded the first time they are needed, so that first start needs a network connection. ESLint, oxlint and Biome run from the version installed in your project.

To start a server where its rule doesn't apply, name it in `language_servers`. To switch one off, put `!` before its name:

```json
{
  "languages": {
    "Python": { "language_servers": ["!basedpyright", "..."] }
  }
}
```

## Highlighting only

These are highlighted without any setup:

- **Languages:** Bash, Batch, C, C++, Clojure, Dart, Elixir, Erlang, Fish, Go, Groovy, Kotlin, Lua, Nix, Objective-C, Perl, PHP, PowerShell, R, Ruby, Scala, Solidity, Swift, Vim script, Zig
- **Web:** GraphQL, HTML, Jinja2, Less, Prisma, SCSS, Svelte, Vue
- **Build and infrastructure:** CMake, Dockerfile, HCL and Terraform, Jenkinsfile and Gradle (as Groovy), Just, Makefile, Meson, Ninja, Starlark
- **Configuration and data:** AWK, Caddyfile, Git attributes, INI (also `.conf`, `.properties`, `.editorconfig`, `.npmrc` and systemd units), jq, KDL, Nginx, Protocol Buffers, Rego, RON, SQL, SSH config, Text Proto, Thrift, TOML, Typst, WIT, XML

Java and C# are highlighted too before their extensions are installed. An installed extension takes the place of the built-in language with the same name.

To use a language for other file names, list them in `file_types`:

```json
{
  "file_types": { "Groovy": ["*.pipeline"] }
}
```

## TypeScript and JavaScript

`tsgo` is the native TypeScript server. Projects with a TypeScript older than 6, and TypeScript 6 projects with `"ignoreDeprecations": "6.0"`, use `vtsls` with their own TypeScript instead.

To use your own build of `tsgo`, set its arguments as well:

```json
{
  "lsp": {
    "tsgo": {
      "binary": { "path": "/path/to/tsgo", "arguments": ["--lsp", "--stdio"] }
    }
  }
}
```

[`tsrs`](https://github.com/oxc-project/tsrs), an experimental port of `tsgo` to Rust that aims to use less memory, is available as a replacement:

```json
{
  "languages": {
    "TypeScript": { "language_servers": ["tsrs", "!tsgo", "!vtsls", "..."] },
    "TSX": { "language_servers": ["tsrs", "!tsgo", "!vtsls", "..."] },
    "JavaScript": { "language_servers": ["tsrs", "!tsgo", "!vtsls", "..."] }
  }
}
```

## Linting and formatting

- ESLint checks a file when you pause typing. To check only on save, set `lsp.eslint.settings.run` to `"onSave"`.
- If a project uses Biome and doesn't install Prettier, Flint formats with Biome.
- Saving doesn't reformat the languages in [Highlighting only](#highlighting-only). To format one with Prettier, name it as the formatter: `"languages": { "HTML": { "formatter": "prettier" } }`.
- Prettier writes LF line endings unless its options say otherwise. For files with CRLF, set `"endOfLine": "crlf"` in the Prettier configuration. With `"auto"`, Flint changes them to LF.
- oxlint and Biome take their options from `lsp.oxlint.settings` and `lsp.biome.settings`.

## Java and C#

Flint installs these two as extensions when you open such a project. To prevent that:

```json
{
  "auto_install_extensions": { "java": false, "csharp": false }
}
```

If the download fails, a notification shows why and has a Try Again button. Flint also tries again when you open a Java or C# file.

Java needs a JDK. C# needs a .NET runtime; Flint finds one in `~/.dotnet` by itself.

There is no extension marketplace. Other extensions can be installed from a folder on your disk with Install Dev Extension on the Extensions page.

## Memory

Each project, and each worktree, runs its own servers. Folders opened together in one project share a server where they can; ESLint always runs once per folder. Closing the project's tab stops them. The [Language Services](tool-windows.md#language-services) tool window shows how much memory each one uses.

Switching to another project for a moment stops nothing. The servers of a project in a background tab stop after 10 minutes, and `rust-analyzer`, `jdtls` and Roslyn after two hours, because they take long to load a project again. These slow servers stop earlier, but not in the first 10 minutes, when more than two of them run in background tabs or when macOS runs short of memory; the tabs that you left longest ago lose theirs first. Tabs that Flint restored at startup start theirs when you first open them. The problems found so far stay, and Project Diagnostics shows "Checking again…" until the servers have confirmed them, or "May be outdated" if a server failed or needs unusually long. Servers keep running while they index, while a request is unanswered or while a file has unsaved changes, and up to five minutes longer while files change on disk. ESLint needs some seconds to load a project again; oxlint is faster in projects that use it.

To change the 10 minutes, which also changes the two hours in proportion, or to keep all servers running with `0`:

```json
{
  "global_lsp_settings": {
    "stop_in_background_after_minutes": 30,
    "max_slow_servers_in_background": 1
  }
}
```

| Server   | Default limit                                                                                         | How to change it                                                            |
| -------- | ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `tsgo`   | A quarter of the Mac's memory, between 2 and 8 GiB. Above it the server gets slower but keeps working | `lsp.tsgo.binary.env.GOMEMLIMIT`, for example `"6GiB"`                      |
| `jdtls`  | 2 GB                                                                                                  | `lsp.jdtls.settings.max_memory`                                             |
| `eslint` | 8 GB                                                                                                  | `lsp.eslint.settings.execArgv`, for example `["--max-old-space-size=4096"]` |

If `tsgo` uses too much memory, keep large packages out of its automatic imports:

```json
{
  "lsp": {
    "tsgo": {
      "settings": {
        "js/ts": {
          "preferences": {
            "autoImportFileExcludePatterns": ["**/node_modules/@aws-sdk/**"]
          }
        }
      }
    }
  }
}
```

Excluding a folder in Flint doesn't change which files `tsgo` loads. Use `include` and `exclude` in `tsconfig.json` for that.
