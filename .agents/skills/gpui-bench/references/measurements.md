# Measurements

- [Choose the metric](#choose-the-metric)
- [What the metrics mean](#what-the-metrics-mean)
- [Where they work](#where-they-work)
- [The frame report](#the-frame-report)
- [Headless rendering](#headless-rendering)
- [Benchmarks without GPUI](#benchmarks-without-gpui)

## Choose the metric

Criterion analyzes one metric with confidence intervals. The others are printed per iteration in the GPUI report as median, minimum and maximum. `BENCH_MEASUREMENT` picks the main one:

| Value                     | Criterion analyzes                          |
| ------------------------- | ------------------------------------------- |
| not set                   | Wall time                                   |
| `instructions`            | Instructions of the whole process           |
| `foreground-instructions` | Instructions of the benchmark thread        |
| `allocations`             | Heap allocations of the whole process       |
| `foreground-allocations`  | Heap allocations of the benchmark thread    |
| `wall-time`               | Wall time, without collecting anything else |

If the chosen metric isn't available, the run fails.

For a limit in CI on the cost of a frame, use `foreground-instructions`. It leaves out background threads and the GPU driver, whose work varies between runs.

Baselines are stored by benchmark name, not by metric. Use a different `--save-baseline` name for each metric.

## What the metrics mean

- **Instructions** barely vary, so they show small regressions. They don't see waiting, memory stalls or GPU work. Never claim lower latency from instructions alone; show wall time and frames next to them.
- **Foreground share of instructions** shows work moving between the foreground and the background even when the total stays the same.
- **IPC** (instructions per cycle) that falls while instructions stay flat means worse cache or branch behavior, not more work.
- **Foreground context switches** count how often a frame waited for a lock, a channel or the GPU.
- **Page faults** hint at fresh memory being touched.
- **Allocations** are counted by `CountingAllocator`, which `gpui::bench_main!` installs. Don't declare a `#[global_allocator]` yourself. Use `gpui::bench_main!(allocator = MyAllocator; benches)` to wrap another one, or `allocator = none;` to count nothing. Elements in GPUI's arena don't count once it is warm.

## Where they work

|                             | Linux                                                                                    | Apple Silicon                                     |
| --------------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------- |
| Instructions, cycles, IPC   | Needs `perf_event_paranoid` at 2 or lower, or `CAP_PERFMON`; often blocked in containers | Yes; the foreground ones not in a virtual machine |
| Cache and branch misses     | Same as above                                                                            | No                                                |
| Foreground context switches | Yes                                                                                      | No                                                |
| Page faults, allocations    | Yes                                                                                      | Yes                                               |

A metric that isn't available is skipped with a note, unless it is the main one.

## The frame report

`BenchReport` is printed once per benchmark and input. It has the secondary metrics, the time from a change to the drawn frame, draw durations, intervals between presented frames, invalidations per frame, the durations of foreground tasks, actions and input, and how often and how far the frame budget was exceeded.

- An overrun is a missed deadline in the benchmark, not a frame that a display dropped. There is no display.
- The report can include Criterion's warm-up. Read `BenchReport` in `crates/gpui` before you rely on its sample count.

## Headless rendering

`#[gpui::bench]` draws without a window. On macOS it uses Metal, so shaping text, the sprite atlas, building the scene and submitting it to the GPU are all measured. On Linux it uses the wgpu renderer if a GPU adapter is available. Without a renderer the scene is thrown away and GPU submission isn't measured. Say in your report which one you had.

## Benchmarks without GPUI

`bench_metrics` doesn't depend on GPUI, so any Criterion benchmark can use the same metrics:

```rust
criterion_group! {
    name = benches;
    config = Criterion::default()
        .with_measurement(bench_metrics::BenchMeasurement::from_env_or_exit());
    targets = my_benchmarks
}
```

The functions then take `&mut Criterion<bench_metrics::BenchMeasurement>`. To print the other metrics too, run the routine through a report:

```rust
let report = bench_metrics::MetricReport::new();
group.bench_function("append", |b| report.iter(b, || rope.append(small.clone())));
report.print("  ");
```
