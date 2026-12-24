# zlog

Logging for Flint. Set `ZED_LOG` to choose what is logged; without it, `RUST_LOG` is used.

```sh
ZED_LOG=info,project=debug,editor=off
```

- The levels are `off` (or `none`), `error`, `warn`, `info`, `debug` and `trace`.
- A level without a name applies to everything. The default is `info`.
- A name without a level turns on all levels for that module.
