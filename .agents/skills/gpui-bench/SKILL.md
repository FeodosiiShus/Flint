---
name: gpui-bench
description: >-
  Write, run, review and interpret GPUI benchmarks and profiles in this
  repository. Use whenever the task is about UI speed: a slow or janky panel,
  dropped frames, scrolling hitches, input lag, a UI hang, proving that a change
  made something faster, `#[gpui::bench]`, BenchAppContext, BENCH_MEASUREMENT,
  Criterion results, or Instruments and xctrace profiles, even if the user
  doesn't say "benchmark".
---

# GPUI benchmarks

The goal is a responsive UI. Work that finishes sooner but blocks input and frames for longer is a regression, so a benchmark here measures both the longest stall and the total time.

## 1. Frame the question

Work these out from the issue, the code or a trace, and ask only for what you can't find:

- What does the user notice: a stall, dropped frames, input lag, slow completion, a hang?
- What starts the work in the app, and what path does it take: queue, background work, foreground update, layout, paint, present?
- Which input sizes go from fine to bad? Pick a small, a medium and a severe one.
- What proves that the work was done completely, so that a faster run that loses work gets caught?

## 2. Build it like production

- Use the production constructors, storage, executors and rendering. Simulate only the outer edge, such as a pty, a server or a file event.
- Don't use `TestAppContext`, fake clocks or fake file systems, and don't enable any crate's `test-support` feature. Those change scheduling and data structures, so the numbers would describe the tests and not the app.
- If you need something that only tests can reach, move the shared logic into one function and expose the smallest wrapper behind the `bench-support` feature. (`bench` is an old alias of it.)
- To reproduce a stall in a queue or stream, send more than the queue holds and keep producing while it drains. A burst that fits into the queue never shows it.
- Keep something visible running next to the heavy work, such as a spinner or a scrolling list. Otherwise a blocked foreground thread doesn't show.
- Build inputs outside the measured closure, and assert the result outside it too. Say whether caches are warm or cold.

`crates/gpui_platform/benches` has the examples to copy: `inspector_render.rs` and `randomized_element_tree.rs`. A new benchmark needs a `[[bench]]` entry with `harness = false` and `required-features = ["bench-support"]`. The benchmarks of other crates (`rope`, `language`, `project_panel`, `fuzzy_nucleo`, `extension_host`) are plain Criterion ones, and some use `test-support`; don't copy their setup for UI work.

Check that `test-support` stays out. Cargo merges features across a whole package, so check the package, not the one target:

```sh
cargo tree -p <package> --features bench-support -e normal,build,dev,features | grep -F 'feature "test-support"'
```

This must print nothing. If another benchmark in the package needs `test-support`, put yours into a different package.

## 3. Pick how to measure

| What you measure                               | Use                                                 |
| ---------------------------------------------- | --------------------------------------------------- |
| Synchronous code                               | `cx.bench_iter(\|cx\| ...)`                         |
| A `Task`, until it completes                   | `cx.bench_task(\|cx\| ...)`                         |
| A `Task` that needs fresh input each time      | `cx.bench_batched_task(setup, run)`                 |
| Drawing frames of a view                       | `cx.bench_renderer(view, \|view, window, cx\| ...)` |
| Input and the frames it causes, over a session | `cx.bench_renderer_session(timeout, setup, input)`  |

```rust
#[gpui::bench(inputs = sizes(), input_name = "items", group = "List update", sample_size = 10)]
fn update_list(size: &usize, cx: &mut gpui::BenchAppContext) { ... }

gpui::bench_group!(benches, update_list);
gpui::bench_main!(benches);
```

- `group`, `input_name` and `sample_size` work only together with `inputs`. `fps` sets the frame budget; the default is 120, which gives 8.33 ms.
- For random input take a `StdRng` parameter. `SEED` and `iterations` then work as in `#[gpui::test]`.
- `bench_renderer` needs a view that is in the window's tree. Drawing a detached entity measures nothing.
- Don't call `run_until_idle` in the measured part. The app doesn't drain all work before each frame either.

To count instructions or allocations instead of time, read [references/measurements.md](references/measurements.md). It also covers the frame report and what the headless renderer does and doesn't measure.

## 4. Run

```sh
cargo bench -p <package> --bench <target> --features bench-support --profile release-fast -- <filter>
```

- Give every run a hard limit of five minutes.
- Do a short run first to see that it works, then the measured one.
- Never run two benchmarks at the same time, and don't let agents do it either. They disturb each other's results.

## 5. Compare before and after

1. Write the benchmark first and see it reproduce the problem on the old code.
2. Run the same benchmark code on both versions, with the same profile, features, inputs and machine. A separate worktree for the old version helps.
3. If the numbers jump around, alternate between the versions.
4. If a number changes and you don't know why, or before you choose what to optimize, take a profile: [references/profiling.md](references/profiling.md).

Do less work before you do it faster: fewer calls, only the visible or changed part, fewer copies and allocations. Low-level tricks come last.

Where possible, add a normal test for the underlying rule, such as "handles at most N items per update". Don't assert wall-clock time in a test.

## 6. Report

Start with whether the problem was reproduced and whether the change fixes it. Then give:

- commits, command, machine, frame rate and inputs;
- foreground time and frame overruns at p50, p95, p99 and the maximum, and total time, before and after;
- what got worse, if anything;
- how you know that the work was complete;
- the limits, such as noise or a renderer that doesn't draw to the GPU.

If a result doesn't support a claim, name what the measurement can't see. An instruction count, for example, misses waiting on locks, memory stalls and the GPU, so it can't show lower latency.

Report only numbers you measured. If you couldn't run the benchmark, say so.
