//! Perf profiler for Zed tests. Outputs timings of tests marked with the `#[perf]`
//! attribute to stdout in Markdown. See the documentation of `util_macros::perf`
//! for usage details on the actual attribute.
//!
//! # Setup
//! Make sure `hyperfine` is installed and in the shell path.
//!
//! # Usage
//! Calling this tool rebuilds the targeted crate(s) with some cfg flags set for the
//! perf proc macro *and* enables optimisations (`release-fast` profile), so expect
//! it to take a little while.
//!
//! To test an individual crate, run:
//! ```sh
//! cargo perf-test -p $CRATE
//! ```
//!
//! To test everything (which will be **VERY SLOW**), run:
//! ```sh
//! cargo perf-test --workspace
//! ```
//!
//! Some command-line parameters are also recognised by this profiler. To filter
//! out all tests below a certain importance (e.g. `important`), run:
//! ```sh
//! cargo perf-test $WHATEVER -- --important
//! ```
//!
//! Similarly, to skip outputting progress to the command line, pass `-- --quiet`.
//! These flags can be combined.
//!
//! ## Comparing runs
//! Passing `--json=ident` will save per-crate run files in `.perf-runs`, e.g.
//! `cargo perf-test -p gpui -- --json=blah` will result in `.perf-runs/blah.gpui.json`
//! being created (unless no tests were run). These results can be automatically
//! compared. To do so, run `cargo perf-compare new-ident old-ident`.
//!
//! To save the markdown output to a file instead, run `cargo perf-compare --save=$FILE
//! new-ident old-ident`.
//!
//! NB: All files matching `.perf-runs/ident.*.json` will be considered when
//! doing this comparison, so ensure there aren't leftover files in your `.perf-runs`
//! directory that might match that!
//!
//! # Notes
//! This should probably not be called manually unless you're working on the profiler
//! itself; use the `cargo perf-test` alias (after building this crate) instead.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]

mod implementation;

use implementation::{FailKind, Importance, Output, TestMdata, Timings, consts};

use smol::process::Command;

use std::{
    fs::OpenOptions,
    io::{Read, Write},
    num::NonZero,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// How many iterations to attempt the first time a test is run.
const DEFAULT_ITER_COUNT: NonZero<usize> = NonZero::new(3).unwrap();
/// Multiplier for the iteration count when a test doesn't pass the noise cutoff.
const ITER_COUNT_MUL: NonZero<usize> = NonZero::new(4).unwrap();

/// Do we keep stderr empty while running the tests?
static QUIET: AtomicBool = AtomicBool::new(false);

/// Report a failure into the output and skip an iteration.
macro_rules! fail {
    ($output:ident, $name:expr, $kind:expr) => {{
        $output.failure($name, None, None, $kind);
        continue;
    }};
    ($output:ident, $name:expr, $mdata:expr, $kind:expr) => {{
        $output.failure($name, Some($mdata), None, $kind);
        continue;
    }};
    ($output:ident, $name:expr, $mdata:expr, $count:expr, $kind:expr) => {{
        $output.failure($name, Some($mdata), Some($count), $kind);
        continue;
    }};
}

/// How does this perf run return its output?
enum OutputKind<'a> {
    /// Print markdown to the terminal.
    Markdown,
    /// Save JSON to a file.
    Json(&'a Path),
}

impl OutputKind<'_> {
    /// Logs the output of a run as per the `OutputKind`.
    fn log(&self, output: &Output, t_bin: &str) -> anyhow::Result<()> {
        match self {
            OutputKind::Markdown => println!("{output}"),
            OutputKind::Json(ident) => {
                // `CARGO_MANIFEST_DIR` is this crate's directory, `tooling/perf`;
                // two levels up is the workspace root, where `.perf-runs` lives.
                let wspace_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?)
                    .join("..")
                    .join("..");
                let runs_dir = PathBuf::from(&wspace_dir).join(consts::RUNS_DIR);
                std::fs::create_dir_all(&runs_dir)?;
                if ident.to_string_lossy().is_empty() {
                    anyhow::bail!("FATAL: Empty filename specified!");
                }
                // Cargo names test binaries `<crate>-<hash>`; the crate name
                // (everything before the last `-`) is the infix of the saved
                // run file, e.g. `<ident>.<crate>.json`.
                let test_bin_stripped = Path::new(t_bin)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.rsplit_once('-').map(|(prefix, _)| prefix))
                    .ok_or_else(|| {
                        anyhow::anyhow!("FATAL: Could not parse test binary name {t_bin}")
                    })?;
                let mut file_path = runs_dir.join(ident);
                file_path
                    .as_mut_os_string()
                    .push(format!(".{test_bin_stripped}.json"));
                let mut out_file = OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(&file_path)?;
                out_file.write_all(&serde_json::to_vec(&output)?)?;
                if !QUIET.load(Ordering::Relaxed) {
                    eprintln!("JSON output written to {}", file_path.display());
                }
            }
        }
        Ok(())
    }
}

/// Runs a given metadata-returning function from a test handler, parsing its
/// output into a `TestMdata`.
fn parse_mdata(t_bin: &str, mdata_fn: &str) -> Result<TestMdata, FailKind> {
    let mut cmd = Command::new(t_bin);
    cmd.args([mdata_fn, "--exact", "--nocapture"]);
    let out = smol::block_on(cmd.output()).map_err(|_| FailKind::BadMetadata)?;
    if !out.status.success() {
        return Err(FailKind::BadMetadata);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut version = None;
    let mut iterations = None;
    let mut importance = Importance::default();
    let mut weight = consts::WEIGHT_DEFAULT;
    for line in stdout
        .lines()
        .filter_map(|l| l.strip_prefix(consts::MDATA_LINE_PREF))
    {
        let mut items = line.split_whitespace();
        // For v0, we know the ident always comes first, then one field.
        match items.next().ok_or(FailKind::BadMetadata)? {
            consts::VERSION_LINE_NAME => {
                let v = items
                    .next()
                    .ok_or(FailKind::BadMetadata)?
                    .parse::<u32>()
                    .map_err(|_| FailKind::BadMetadata)?;
                if v > consts::MDATA_VER {
                    return Err(FailKind::VersionMismatch);
                }
                version = Some(v);
            }
            consts::ITER_COUNT_LINE_NAME => {
                // This should never be zero!
                iterations = Some(
                    items
                        .next()
                        .ok_or(FailKind::BadMetadata)?
                        .parse::<usize>()
                        .map_err(|_| FailKind::BadMetadata)?
                        .try_into()
                        .map_err(|_| FailKind::BadMetadata)?,
                );
            }
            consts::IMPORTANCE_LINE_NAME => {
                importance = match items.next().ok_or(FailKind::BadMetadata)? {
                    "critical" => Importance::Critical,
                    "important" => Importance::Important,
                    "average" => Importance::Average,
                    "iffy" => Importance::Iffy,
                    "fluff" => Importance::Fluff,
                    _ => return Err(FailKind::BadMetadata),
                };
            }
            consts::WEIGHT_LINE_NAME => {
                weight = items
                    .next()
                    .ok_or(FailKind::BadMetadata)?
                    .parse::<u8>()
                    .map_err(|_| FailKind::BadMetadata)?;
            }
            _ => return Err(FailKind::BadMetadata),
        }
    }

    Ok(TestMdata {
        version: version.ok_or(FailKind::BadMetadata)?,
        // Iterations may be determined by us and thus left unspecified.
        iterations,
        // In principle this should always be set, but just for the sake of
        // stability allow the potentially-breaking change of not reporting the
        // importance without erroring. Maybe we want to change this.
        importance,
        // Same with weight.
        weight,
    })
}

/// Returns the path of the workspace's `.perf-runs` directory, where saved
/// perf runs live.
fn compare_runs_dir() -> anyhow::Result<PathBuf> {
    // `CARGO_MANIFEST_DIR` is this crate's directory, `tooling/perf`; two
    // levels up is the workspace root, where `.perf-runs` lives.
    let wspace_dir = std::env::var("CARGO_MANIFEST_DIR")?;
    Ok(PathBuf::from(wspace_dir)
        .join("..")
        .join("..")
        .join(consts::RUNS_DIR))
}

/// Compares the perf results of two profiles as per the arguments passed in.
fn compare_profiles(args: &[String], runs_dir: &Path) -> anyhow::Result<()> {
    let mut save_to = None;
    let mut ident_idx = 0;
    if let Some(a) = args.first()
        && a.starts_with("--save")
    {
        save_to = Some(
            a.strip_prefix("--save=")
                .ok_or_else(|| anyhow::anyhow!("FATAL: save param formatted incorrectly"))?,
        );
        ident_idx = 1;
    }
    let ident_new = args
        .get(ident_idx)
        .ok_or_else(|| anyhow::anyhow!("FATAL: missing identifier for new run"))?;
    let ident_old = args
        .get(ident_idx + 1)
        .ok_or_else(|| anyhow::anyhow!("FATAL: missing identifier for old run"))?;
    let mut outputs_new = Output::blank();
    let mut outputs_old = Output::blank();

    for e in runs_dir.read_dir()? {
        let Ok(entry) = e else { continue };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let mut elems = name.split('.').skip(1);
        let Some(prefix) = elems.next() else { continue };
        if elems.next() != Some("json") || elems.next().is_some() {
            continue;
        }
        let is_new = name.starts_with(ident_new);
        let is_old = name.starts_with(ident_old);
        if !is_new && !is_old {
            continue;
        }
        let path = entry.path();
        let mut buffer = Vec::new();
        let mut file = OpenOptions::new()
            .read(true)
            .open(&path)
            .map_err(|err| anyhow::anyhow!("FATAL: could not read {}: {err}", path.display()))?;
        file.read_to_end(&mut buffer)
            .map_err(|err| anyhow::anyhow!("FATAL: could not read {}: {err}", path.display()))?;
        let o_other: Output = serde_json::from_slice(&buffer)
            .map_err(|err| anyhow::anyhow!("FATAL: could not parse {}: {err}", path.display()))?;
        if is_old {
            outputs_old.merge(o_other, prefix);
        } else {
            outputs_new.merge(o_other, prefix);
        }
    }

    let res = outputs_new.compare_perf(outputs_old);
    if let Some(filename) = save_to {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(filename)?;
        file.write_all(format!("{res}").as_bytes())?;
    } else {
        println!("{res}");
    }
    Ok(())
}

/// Runs a test binary, filtering out tests which aren't marked for perf triage
/// and giving back the list of tests we care about.
///
/// The output of this is an iterator over `test_fn_name, test_mdata_name`.
fn get_tests(t_bin: &str) -> anyhow::Result<Vec<(String, String)>> {
    let mut cmd = Command::new(t_bin);
    // --format=json is nightly-only :(
    cmd.args(["--list", "--format=terse"]);
    let out = match smol::block_on(cmd.output()) {
        Ok(out) if out.status.success() => out,
        Ok(out) => anyhow::bail!(
            "FATAL: test binary {t_bin} exited with {} while listing tests: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(err) => anyhow::bail!("FATAL: could not run test binary {t_bin}: {err}"),
    };
    if !QUIET.load(Ordering::Relaxed) {
        eprintln!("Test binary ran successfully; starting profile...");
    }
    // Parse the test harness output to look for tests we care about.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut test_list: Vec<_> = stdout
        .lines()
        .filter_map(|line| {
            // This should split only in two; e.g.,
            // "app::test::test_arena: test" => "app::test::test_arena:", "test"
            let mut parts = line.split_whitespace();
            // Final byte of t_name is ":", which we need to ignore.
            match (parts.next(), parts.next(), parts.next()) {
                (Some(t_name), Some("test"), None) => t_name.strip_suffix(':'),
                _ => None,
            }
        })
        // Exclude tests that aren't marked for perf triage based on suffix.
        .filter(|t_name| {
            t_name.ends_with(consts::SUF_NORMAL) || t_name.ends_with(consts::SUF_MDATA)
        })
        .collect();

    // Pulling itertools just for .dedup() would be quite a big dependency that's
    // not used elsewhere, so do this on a vec instead.
    test_list.sort_unstable();
    test_list.dedup();

    // Tests should come in pairs with their mdata fn!
    if !test_list.len().is_multiple_of(2) {
        anyhow::bail!("FATAL: Malformed tests in test binary {t_bin}");
    }

    let out = test_list
        .as_chunks_mut::<2>()
        .0
        .iter()
        .map(|&[first, second]| {
            // Be resilient against changes to these constants.
            if consts::SUF_NORMAL < consts::SUF_MDATA {
                (first.to_owned(), second.to_owned())
            } else {
                (second.to_owned(), first.to_owned())
            }
        })
        .collect::<Vec<_>>();
    Ok(out)
}

/// Runs the specified test `count` times, returning the time taken if the test
/// succeeded.
#[inline]
fn spawn_and_iterate(t_bin: &str, t_name: &str, count: NonZero<usize>) -> Option<Duration> {
    let mut cmd = Command::new(t_bin);
    cmd.args([t_name, "--exact"]);
    cmd.env(consts::ITER_ENV_VAR, format!("{count}"));
    // Keep the child's stdin, stdout and stderr out of the way: we only
    // measure its runtime, and any output would corrupt the profiler's own
    // progress and result output.
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    let pre = Instant::now();
    let out = smol::block_on(async {
        let mut child = cmd.spawn().ok()?;
        child.status().await.ok()
    })?;
    let post = Instant::now();
    // The child's output was sent to null above, so there is nothing to keep:
    // all that matters here is whether it succeeded, and how long it took.
    out.success().then_some(post - pre)
}

/// Triage a test to determine the correct number of iterations that it should run.
/// Specifically, repeatedly runs the given test until its execution time exceeds
/// `thresh`, calling `step(iterations)` after every failed run to determine the new
/// iteration count. Returns `None` if the test errored or `step` returned `None`,
/// else `Some(iterations)`.
///
/// Returns `None` if `step(usize)` is not monotonically increasing, or if the test
/// binary is invalid.
fn triage_test(
    t_bin: &str,
    t_name: &str,
    thresh: Duration,
    mut step: impl FnMut(NonZero<usize>) -> Option<NonZero<usize>>,
) -> Option<NonZero<usize>> {
    let mut iter_count = DEFAULT_ITER_COUNT;
    // It's possible that the first loop of a test might be an outlier (e.g. it's
    // doing some caching), in which case we want to skip it.
    let one = NonZero::new(1)?;
    let duration_once = spawn_and_iterate(t_bin, t_name, one)?;
    loop {
        let duration = spawn_and_iterate(t_bin, t_name, iter_count)?;
        if duration.saturating_sub(duration_once) > thresh {
            break Some(iter_count);
        }
        let new = step(iter_count)?;
        if new <= iter_count {
            eprintln!("FATAL: step must be monotonically increasing");
            return None;
        }
        iter_count = new;
    }
}

/// Try to find the hyperfine binary the user has installed.
///
/// The lookup runs at most once: the result is cached, so profiling many
/// tests does not re-probe for the binary each time.
fn hyp_binary() -> Option<PathBuf> {
    const HYP_PATH: &str = "hyperfine";
    fn runs(program: &str) -> bool {
        let mut cmd = Command::new(program);
        cmd.arg("--version");
        smol::block_on(cmd.output()).is_ok_and(|out| out.status.success())
    }
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            if runs(HYP_PATH) {
                Some(PathBuf::from(HYP_PATH))
            } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                let hyp_home = home.join(".cargo/bin/hyperfine");
                hyp_home.exists().then_some(hyp_home)
            } else {
                None
            }
        })
        .clone()
}

/// Profiles a given test with hyperfine, returning the mean and standard deviation
/// for its runtime. If the test errors, returns `None` instead.
fn hyp_profile(
    hyp_binary: &Path,
    t_bin: &str,
    t_name: &str,
    iterations: NonZero<usize>,
) -> Option<Timings> {
    let mut perf_cmd = Command::new(hyp_binary);
    // One warmup run, so caches are warm for the measured runs; export the
    // results as markdown to stdout (`-`) so they can be parsed below without
    // a temporary file. `--style none` keeps hyperfine's own progress display
    // out of that output.
    perf_cmd.args([
        "--style",
        "none",
        "--warmup",
        "1",
        "--export-markdown",
        "-",
        "--time-unit",
        "millisecond",
        &format!("{t_bin} --exact {t_name}"),
    ]);
    perf_cmd.env(consts::ITER_ENV_VAR, format!("{iterations}"));
    let p_out = smol::block_on(perf_cmd.output()).ok()?;
    if !p_out.status.success() {
        return None;
    }
    let cmd_output = String::from_utf8_lossy(&p_out.stdout);
    // The results row is the fourth line of hyperfine's markdown table. Don't
    // use `last()` for it: the export ends with a trailing newline, so the
    // last line is blank rather than the row we want.
    let results_line = cmd_output.lines().nth(3)?;
    let mut res_iter = results_line.split_whitespace();
    // Hyperfine reports in `--time-unit millisecond`, so the mean and
    // standard deviation columns of its markdown table are in milliseconds;
    // convert them to `Duration`s (seconds) below.
    let mean_ms: f64 = res_iter.nth(5)?.parse().ok()?;
    let stddev_ms: f64 = res_iter.nth(1)?.parse().ok()?;
    Some(Timings {
        mean: Duration::from_secs_f64(mean_ms / 1000.),
        stddev: Duration::from_secs_f64(stddev_ms / 1000.),
    })
}

fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    // We get passed the test we need to run as the 1st argument after our own name.
    let Some(t_bin) = args.get(1) else {
        eprintln!("FATAL: No test binary or command; this shouldn't be manually invoked!");
        std::process::exit(2);
    };

    if t_bin == "compare" {
        let rest: &[String] = args.get(2..).unwrap_or(&[]);
        let runs_dir = match compare_runs_dir() {
            Ok(dir) => dir,
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        };
        if let Err(err) = compare_profiles(rest, &runs_dir) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    // Minimum test importance we care about this run.
    let mut thresh = Importance::Iffy;
    // Where to print the output of this run.
    let mut out_kind = OutputKind::Markdown;

    for arg in args.iter().skip(2) {
        match arg.as_str() {
            "--critical" => thresh = Importance::Critical,
            "--important" => thresh = Importance::Important,
            "--average" => thresh = Importance::Average,
            "--iffy" => thresh = Importance::Iffy,
            "--fluff" => thresh = Importance::Fluff,
            "--quiet" => QUIET.store(true, Ordering::Relaxed),
            s if s.starts_with("--json") => {
                let Some(ident) = s.strip_prefix("--json=") else {
                    eprintln!("FATAL: Invalid json parameter; pass --json=ident");
                    std::process::exit(2);
                };
                out_kind = OutputKind::Json(Path::new(ident));
            }
            _ => (),
        }
    }
    if !QUIET.load(Ordering::Relaxed) {
        eprintln!("Starting perf check");
    }

    let mut output = Output::default();

    // Spawn and profile an instance of each perf-sensitive test, via hyperfine.
    // Each test is a pair of (test, metadata-returning-fn), so grab both. We also
    // know the list is sorted.
    let i = match get_tests(t_bin) {
        Ok(tests) => tests,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };
    let len = i.len();
    // Look for hyperfine once, before the first test is profiled, so a
    // missing binary stops the run here instead of failing every test.
    let hyp_binary = if i.is_empty() {
        None
    } else {
        match hyp_binary() {
            Some(binary) => Some(binary),
            None => {
                eprintln!("Couldn't find the Hyperfine binary on the system");
                std::process::exit(1);
            }
        }
    };
    for (idx, (t_name, t_mdata)) in i.iter().enumerate() {
        if !QUIET.load(Ordering::Relaxed) {
            eprint!("\rProfiling test {}/{}", idx + 1, len);
        }
        // Pretty-printable stripped name for the test.
        let t_name_pretty = t_name.replace(consts::SUF_NORMAL, "");

        // Get the metadata this test reports for us.
        let t_mdata = match parse_mdata(t_bin, t_mdata) {
            Ok(mdata) => mdata,
            Err(err) => fail!(output, t_name_pretty, err),
        };

        if t_mdata.importance < thresh {
            fail!(output, t_name_pretty, t_mdata, FailKind::Skipped);
        }

        // Time test execution to see how many iterations we need to do in order
        // to account for random noise. This is skipped for tests with fixed
        // iteration counts.
        let final_iter_count = t_mdata.iterations.or_else(|| {
            triage_test(t_bin, t_name, consts::NOISE_CUTOFF, |c| {
                if let Some(c) = c.checked_mul(ITER_COUNT_MUL) {
                    Some(c)
                } else {
                    // This should almost never happen, but maybe..?
                    eprintln!(
                        "WARNING: Ran nearly usize::MAX iterations of test {t_name_pretty}; skipping"
                    );
                    None
                }
            })
        });

        // Don't profile failing tests.
        let Some(final_iter_count) = final_iter_count else {
            fail!(output, t_name_pretty, t_mdata, FailKind::Triage);
        };

        // Now profile!
        let Some(hyp_binary) = hyp_binary.as_deref() else {
            fail!(
                output,
                t_name_pretty,
                t_mdata,
                final_iter_count,
                FailKind::Profile
            );
        };
        if let Some(timings) = hyp_profile(hyp_binary, t_bin, t_name, final_iter_count) {
            output.success(t_name_pretty, t_mdata, final_iter_count, timings);
        } else {
            fail!(
                output,
                t_name_pretty,
                t_mdata,
                final_iter_count,
                FailKind::Profile
            );
        }
    }
    if !QUIET.load(Ordering::Relaxed) {
        if output.is_empty() {
            eprintln!("Nothing to do.");
        } else {
            // If stdout and stderr are on the same terminal, move us after the
            // output from above.
            eprintln!();
        }
    }

    // No need making an empty json file on every empty test bin.
    if output.is_empty() {
        return;
    }

    if let Err(err) = out_kind.log(&output, t_bin) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_perf_compare_rejects_corrupt_matching_run_file() {
        let root =
            std::env::temp_dir().join(format!("perf-test-corrupt-matching-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("new1.gpui.json"), b"not json").unwrap();
        let err = compare_profiles(&["new1".to_owned(), "old1".to_owned()], &root).unwrap_err();
        assert!(err.to_string().contains("new1.gpui.json"), "{err}");
    }

    #[test]
    fn test_perf_compare_ignores_corrupt_nonmatching_run_file() {
        let root = std::env::temp_dir().join(format!(
            "perf-test-corrupt-nonmatching-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("other.gpui.json"), b"not json").unwrap();
        compare_profiles(&["new1".to_owned(), "old1".to_owned()], &root).unwrap();
    }
}
