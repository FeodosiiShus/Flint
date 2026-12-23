# Profiling on macOS

A profile shows where time goes. The benchmark shows whether changing that helps the user. You need both.

## Build

```sh
CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="-C link-arg=-Wl,-no_deduplicate -C codegen-units=1" \
  cargo bench -p <package> --bench <target> --features bench-support --profile release-fast --no-run
dsymutil target/release-fast/deps/<target>-<hash>
```

Without `-no_deduplicate` the linker merges identical functions, and the profile shows wrong names. These flags change the generated code, so don't take timings from this build.

Set the flags with this variable and not with `RUSTFLAGS`, which would replace the flags in `.cargo/config.toml`.

## Record

```sh
xctrace record --template "Time Profiler" --output /tmp/<name>.trace \
  --launch -- target/release-fast/deps/<target>-<hash> --bench <filter> --profile-time 10
```

A Criterion binary needs `--bench` when you start it directly. `--profile-time` repeats the measured code without Criterion's statistics. Keep the recording under five minutes.

## Read

- List the tables with `xctrace export --toc` and export only the one you need, such as `time-sample`. A whole trace is too large to read.
- For stalls, filter to the main thread and to samples where it was running.
- Turn addresses into names with `atos`, using the same binary, dSYM and load address, and `rustfilt`.
- Look at both the functions where time is spent and the callers that lead there. One stack proves nothing.
- If you see a large `<deduplicated_symbol>` entry, the build lacked `-no_deduplicate`. Record again.

Traces can contain environment variables, paths and credentials. Keep them on the machine and don't paste their raw metadata anywhere.
