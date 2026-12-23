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

C, Go and Bash have highlighting only. C++ isn't supported.

Servers are downloaded the first time they are needed, so that first start needs a network connection. ESLint, oxlint and Biome run from the version installed in your project.

To start a server where its rule doesn't apply, name it in `language_servers`. To switch one off, put `!` before its name:

```json
{
  "languages": {
    "Python": { "language_servers": ["!basedpyright", "..."] }
  }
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
- oxlint and Biome take their options from `lsp.oxlint.settings` and `lsp.biome.settings`.

## Java and C#

Flint installs these two as extensions when you open such a project. To prevent that:

```json
{
  "auto_install_extensions": { "java": false, "csharp": false }
}
```

Java needs a JDK. C# needs a .NET runtime; Flint finds one in `~/.dotnet` by itself.

There is no extension marketplace. Other extensions can be installed from a folder on your disk with Install Dev Extension on the Extensions page.

## Memory

Each project, and each worktree, runs its own servers. Closing the project's tab stops them. The [Language Services](tool-windows.md#language-services) tool window shows how much memory each one uses.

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
