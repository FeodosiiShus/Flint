//! Drives the running app from a script of steps and saves screenshots of its windows as the
//! window server composites them, so a UI change can be looked at without opening the app by
//! hand. An app may capture its own windows without the Screen Recording permission.
//!
//! ```sh
//! FLINT_UI_SCRIPT=script/ui-scripts/surfaces.json FLINT_UI_SCRIPT_OUTPUT=target/ui-script \
//!     flint --user-data-dir target/ui-script/data path/to/project
//! ```
//!
//! The app quits when the script ends; a failed step is logged and written to `error.txt` in the
//! output directory.

use anyhow::{Context as _, Result};
use collections::HashMap;
use gpui::{
    AnyWindowHandle, App, AsyncApp, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollWheelEvent,
    Window, point, px,
};
use hdrhistogram::Histogram;
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use workspace::{MultiWorkspace, OpenMode, OpenOptions, Workspace};

const SCRIPT_VARIABLE: &str = "FLINT_UI_SCRIPT";
const OUTPUT_VARIABLE: &str = "FLINT_UI_SCRIPT_OUTPUT";
const DEFAULT_OUTPUT: &str = "target/ui-script";
const WINDOW_TIMEOUT: Duration = Duration::from_secs(60);
/// The app draws while a script runs as a visible window would, even when the window is
/// covered and has stopped its own display link: input reaches the elements of the last drawn
/// frame, so a menu opened by one step only takes the next step's keys once it was drawn.
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
/// Frames drawn after each input step, so what it changed is drawn before the next one.
const FRAMES_AFTER_INPUT: u32 = 3;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    steps: Vec<Step>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    /// Waits, so scans, language servers and animations settle.
    Wait {
        milliseconds: u64,
    },
    /// Dispatches an action by name to the focused element, as a key binding would.
    Action {
        name: String,
        #[serde(default)]
        arguments: Option<serde_json::Value>,
        /// Frames drawn afterwards; 3 by default. With 0, a following `capture` with `frames: 1`
        /// sees the very first frame the input produced.
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Types keystrokes such as `cmd-shift-p`, separated by spaces.
    Keystrokes {
        keys: String,
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Opens a file in the workspace; a relative path starts at the first project folder.
    Open {
        path: PathBuf,
    },
    OpenProject {
        path: PathBuf,
    },
    /// Clicks at a position in logical pixels from the window's top-left corner; a negative `x`
    /// counts from the right edge.
    Click {
        x: f32,
        y: f32,
        #[serde(default)]
        right: bool,
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Moves the mouse to a position, so hovers and tooltips appear.
    Hover {
        x: f32,
        y: f32,
        #[serde(default)]
        frames: Option<u32>,
    },
    Scroll {
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Saves every shown window of the app as `<name>.png`, or `<name>-<n>.png` when there are several,
    /// after drawing `frames` frames (3 by default). Consecutive captures with `frames: 1` record
    /// a transition frame by frame, which shows flicker.
    Capture {
        name: String,
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Records `frames` consecutive frames of the active window without saving any of them in
    /// between, then saves them as `<name>-<n>.png` and logs how many pixels changed from each
    /// frame to the next. Saving a PNG takes seconds, in which the work a surface waits for
    /// finishes, so only a film shows a surface settling frame by frame: a flicker is a frame
    /// that changes a lot after the surface has appeared.
    Film {
        name: String,
        frames: u32,
    },
    /// Runs steps repeatedly, for leak and performance checks.
    Repeat {
        times: usize,
        steps: Vec<Step>,
    },
    /// Logs the process's physical memory footprint, as `footprint` and Activity Monitor report it.
    Memory {
        label: String,
    },
    /// Logs how long the active window's frames took to draw since the previous `frame_times`
    /// step for that window, or since it opened.
    FrameTimes {
        label: String,
    },
    Quit,
}

pub fn run_if_requested(cx: &mut App) {
    let Ok(script_path) = std::env::var(SCRIPT_VARIABLE) else {
        return;
    };
    let output = std::env::var(OUTPUT_VARIABLE)
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(DEFAULT_OUTPUT));
    cx.spawn(async move |cx| {
        // macOS naps an app whose windows are covered: it moves it to slower cores and stretches
        // its timers, so frame times would measure the throttling rather than the app.
        let _app_nap_guard = cx
            .background_executor()
            .prevent_app_nap("running a UI script");
        let started = Instant::now();
        let result = run_script(Path::new(&script_path), &output, cx).await;
        match &result {
            Ok(()) => log::info!("UI script finished in {:?}", started.elapsed()),
            Err(error) => {
                log::error!("UI script failed: {error:#}");
                if let Err(write_error) =
                    std::fs::write(output.join("error.txt"), format!("{error:#}\n"))
                {
                    log::error!("could not write the UI script error: {write_error}");
                }
            }
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

async fn run_script(script_path: &Path, output: &Path, cx: &mut AsyncApp) -> Result<()> {
    let script: Script = serde_json::from_str(
        &std::fs::read_to_string(script_path)
            .with_context(|| format!("reading the UI script {}", script_path.display()))?,
    )
    .with_context(|| format!("parsing the UI script {}", script_path.display()))?;
    std::fs::create_dir_all(output)
        .with_context(|| format!("creating the output directory {}", output.display()))?;
    wait_for_workspace_window(cx).await?;
    let mut run = Run {
        output: output.to_path_buf(),
        reported_frames: HashMap::default(),
    };
    run_steps(&script.steps, &mut run, cx).await
}

struct Run {
    output: PathBuf,
    reported_frames: HashMap<AnyWindowHandle, Histogram<u64>>,
}

async fn wait_for_workspace_window(cx: &mut AsyncApp) -> Result<()> {
    let deadline = Instant::now() + WINDOW_TIMEOUT;
    loop {
        let has_workspace = cx.update(|cx| {
            cx.windows()
                .iter()
                .any(|window| window.downcast::<MultiWorkspace>().is_some())
        });
        if has_workspace {
            return Ok(());
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "no workspace window opened within {WINDOW_TIMEOUT:?}"
        );
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
}

async fn run_steps(steps: &[Step], run: &mut Run, cx: &mut AsyncApp) -> Result<()> {
    for step in steps {
        log::info!("UI script step: {step:?}");
        run_step(step, run, cx)
            .await
            .with_context(|| format!("running {step:?}"))?;
    }
    Ok(())
}

#[expect(clippy::too_many_lines, reason = "Has to be split")]
async fn run_step(step: &Step, run: &mut Run, cx: &mut AsyncApp) -> Result<()> {
    match step {
        Step::Wait { milliseconds } => {
            draw_frames_for(Duration::from_millis(*milliseconds), cx).await?;
        }
        Step::Action {
            name,
            arguments,
            frames,
        } => {
            active_window(cx)?.update(cx, |_, window, cx| -> Result<()> {
                let action = cx.build_action(name, arguments.clone())?;
                window.dispatch_action(action, cx);
                Ok(())
            })??;
            draw_frames_after_input(frames.unwrap_or(FRAMES_AFTER_INPUT), cx).await?;
        }
        Step::Keystrokes { keys, frames } => {
            let keystrokes = keys
                .split_whitespace()
                .map(Keystroke::parse)
                .collect::<Result<Vec<_>, _>>()?;
            for keystroke in keystrokes {
                active_window(cx)?
                    .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))?;
                draw_frames_after_input(frames.unwrap_or(FRAMES_AFTER_INPUT), cx).await?;
            }
        }
        Step::Open { path } => {
            let window = active_window(cx)?
                .downcast::<MultiWorkspace>()
                .context("the active window is not a workspace")?;
            let open = window.update(cx, |multi_workspace, window, cx| {
                multi_workspace.workspace().update(cx, |workspace, cx| {
                    let path = path_in_project(workspace, path, cx)?;
                    anyhow::Ok(workspace.open_abs_path(path, OpenOptions::default(), window, cx))
                })
            })??;
            open.await?;
            draw_frames_after_input(FRAMES_AFTER_INPUT, cx).await?;
        }
        Step::OpenProject { path } => {
            let window = active_window(cx)?
                .downcast::<MultiWorkspace>()
                .context("the active window is not a workspace")?;
            let open = window.update(cx, |multi_workspace, window, cx| {
                let path = path_in_project(multi_workspace.workspace().read(cx), path, cx)?;
                let path = std::fs::canonicalize(&path)
                    .with_context(|| format!("resolving {}", path.display()))?;
                anyhow::Ok(multi_workspace.open_project(vec![path], OpenMode::Activate, window, cx))
            })??;
            open.await?;
            draw_frames_after_input(FRAMES_AFTER_INPUT, cx).await?;
        }
        Step::Click {
            x,
            y,
            right,
            frames,
        } => {
            let button = if *right {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            active_window(cx)?.update(cx, |_, window, cx| {
                let position = window_position(window, *x, *y);
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }),
                    cx,
                );
            })?;
            draw_frames_after_input(frames.unwrap_or(FRAMES_AFTER_INPUT), cx).await?;
        }
        Step::Hover { x, y, frames } => {
            active_window(cx)?.update(cx, |_, window, cx| {
                let position = window_position(window, *x, *y);
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
            })?;
            draw_frames_after_input(frames.unwrap_or(FRAMES_AFTER_INPUT), cx).await?;
        }
        Step::Scroll {
            x,
            y,
            delta_x,
            delta_y,
            frames,
        } => {
            active_window(cx)?.update(cx, |_, window, cx| {
                let position = window_position(window, *x, *y);
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::ScrollWheel(ScrollWheelEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(*delta_x), px(*delta_y))),
                        ..Default::default()
                    }),
                    cx,
                );
            })?;
            draw_frames_after_input(frames.unwrap_or(FRAMES_AFTER_INPUT), cx).await?;
        }
        Step::Capture { name, frames } => {
            capture_windows(name, frames.unwrap_or(FRAMES_AFTER_INPUT), &run.output, cx).await?
        }
        Step::Film { name, frames } => film_active_window(name, *frames, &run.output, cx).await?,
        Step::Repeat { times, steps } => {
            for _ in 0..*times {
                Box::pin(run_steps(steps, run, cx)).await?;
            }
        }
        Step::Memory { label } => {
            log::info!(
                "UI script memory {label}: {} MB physical footprint",
                physical_footprint()? / (1024 * 1024)
            );
        }
        Step::FrameTimes { label } => {
            let window = active_window(cx)?;
            let frames = window.update(cx, |_, window, _| window.frame_duration_snapshot())?;
            let mut draw = frames.draw_duration_histogram.clone();
            if let Some(reported) = run
                .reported_frames
                .insert(window, frames.draw_duration_histogram)
            {
                draw.subtract(reported)
                    .context("removing the frames reported before")?;
            }
            let milliseconds = |nanoseconds: u64| nanoseconds as f64 / 1_000_000.;
            log::info!(
                "UI script frame times {label}: {} frames drawn, median {:.2} ms, 95th percentile {:.2} ms, 99th {:.2} ms, slowest {:.2} ms",
                draw.len(),
                milliseconds(draw.value_at_quantile(0.5)),
                milliseconds(draw.value_at_quantile(0.95)),
                milliseconds(draw.value_at_quantile(0.99)),
                milliseconds(draw.max()),
            );
        }
        Step::Quit => cx.update(|cx| cx.quit()),
    }
    Ok(())
}

fn window_position(window: &Window, x: f32, y: f32) -> Point<Pixels> {
    let from_left = if x < 0. {
        window.viewport_size().width + px(x)
    } else {
        px(x)
    };
    point(from_left, px(y))
}

fn path_in_project(workspace: &Workspace, path: &Path, cx: &App) -> Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let project_folder = workspace
        .project()
        .read(cx)
        .visible_worktrees(cx)
        .next()
        .map(|worktree| worktree.read(cx).abs_path())
        .context("the workspace has no project folder")?;
    Ok(project_folder.join(path))
}

fn active_window(cx: &mut AsyncApp) -> Result<AnyWindowHandle> {
    cx.update(|cx| {
        cx.active_window()
            .or_else(|| cx.windows().into_iter().next())
    })
    .context("the app has no window")
}

async fn draw_frames_for(duration: Duration, cx: &mut AsyncApp) -> Result<()> {
    let deadline = Instant::now() + duration;
    loop {
        draw_frame(cx)?;
        if Instant::now() >= deadline {
            return Ok(());
        }
        cx.background_executor().timer(FRAME_INTERVAL).await;
    }
}

async fn draw_frames_after_input(frames: u32, cx: &mut AsyncApp) -> Result<()> {
    for _ in 0..frames {
        cx.background_executor().timer(FRAME_INTERVAL).await;
        draw_frame(cx)?;
    }
    Ok(())
}

fn draw_frame(cx: &mut AsyncApp) -> Result<()> {
    for window in cx.update(|cx| cx.windows()) {
        window.update(cx, |_, window, cx| window.draw_and_present(cx))?;
    }
    Ok(())
}

async fn capture_windows(name: &str, frames: u32, output: &Path, cx: &mut AsyncApp) -> Result<()> {
    draw_frames_after_input(frames, cx).await?;
    // The last frame reaches the window server when Core Animation commits it at the end of this
    // run loop pass, so the capture waits for the next one.
    cx.background_executor().timer(FRAME_INTERVAL).await;
    let mut windows = cx.update(|cx| cx.windows());
    windows.retain(|window| {
        window
            .update(cx, |_, window, _| window.displaced_by().is_none())
            .unwrap_or(false)
    });
    for (index, window) in windows.iter().enumerate() {
        let image = window.update(cx, |_, window, _| window.capture_composited_image())??;
        let file_name = if windows.len() == 1 {
            format!("{name}.png")
        } else {
            format!("{name}-{}.png", index + 1)
        };
        let path = output.join(file_name);
        image
            .save(&path)
            .with_context(|| format!("saving {}", path.display()))?;
        log::info!("UI script captured {}", path.display());
    }
    Ok(())
}

/// A channel difference below this is the glass's own noise and does not count as a change.
pub(super) const FILM_CHANGE_THRESHOLD: u8 = 6;
/// A frame that changes this much of the window, in percent, is where a surface appears.
const FILM_APPEARANCE_PERCENT: f64 = 0.5;
/// A frame after the surface appeared that changes this much, in percent, is a flicker: the
/// surface was shown before it was final.
const FILM_FLICKER_PERCENT: f64 = 0.3;
/// A moving surface that ends up this much further from its final form than in the frame before,
/// in [`color_distance`], flickers. A panel of text that goes blank for a frame is about 1.
const FILM_RETREAT_DISTANCE: f64 = 0.02;

async fn film_active_window(
    name: &str,
    frames: u32,
    output: &Path,
    cx: &mut AsyncApp,
) -> Result<()> {
    let window = active_window(cx)?;
    let mut film = Vec::with_capacity(frames as usize);
    for _ in 0..frames {
        draw_frames_after_input(1, cx).await?;
        // The frame reaches the window server when Core Animation commits it at the end of this
        // run loop pass, so the capture waits for the next one.
        cx.background_executor().timer(FRAME_INTERVAL).await;
        film.push(window.update(cx, |_, window, _| window.capture_composited_image())??);
    }
    let mut changes = Vec::with_capacity(film.len());
    for (index, image) in film.iter().enumerate() {
        let path = output.join(format!("{name}-{:03}.png", index + 1));
        image
            .save(&path)
            .with_context(|| format!("saving {}", path.display()))?;
        let percent = index
            .checked_sub(1)
            .and_then(|previous| film.get(previous))
            .map(|previous| {
                changed_pixels(previous, image) as f64 * 100.
                    / (image.width() as f64 * image.height() as f64)
            });
        match percent {
            Some(percent) => log::info!(
                "UI script film {name} frame {}: {percent:.2}% of the window changed",
                index + 1
            ),
            None => log::info!("UI script film {name} frame {}: first frame", index + 1),
        }
        changes.push(percent.unwrap_or(0.));
    }
    let distances_to_final = film
        .last()
        .map(|last| {
            film.iter()
                .map(|image| color_distance(image, last))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let moving = cx.update(|cx| ui::surfaces_move(cx));
    match film_verdict(&changes, &distances_to_final, moving) {
        FilmVerdict::NothingAppeared => log::info!("UI script film {name}: nothing appeared"),
        FilmVerdict::Settled { appeared, settled } => log::info!(
            "UI script film {name}: appeared in frame {appeared}, settled in frame {settled}, no flicker"
        ),
        FilmVerdict::Flickers { appeared, frames } => log::warn!(
            "UI script film {name}: appeared in frame {appeared} and flickers in {}",
            frames
                .iter()
                .map(|(frame, percent)| format!("frame {frame} ({percent:.2}%)"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
pub(super) enum FilmVerdict {
    NothingAppeared,
    /// Frames are counted from 1.
    Settled {
        appeared: usize,
        settled: usize,
    },
    Flickers {
        appeared: usize,
        frames: Vec<(usize, f64)>,
    },
}

/// Whether the surface a film shows reached its final form without a flicker, from how much of
/// the window each frame changed from the one before (`changes`) and from the last frame
/// (`distances_to_final`, see [`color_distance`]).
///
/// A surface that does not move has to appear in its final form, so anything that changes after
/// it appeared is a flicker. A surface that moves in fades and travels for a few frames, but each
/// of them is closer to its final form than the one before: a frame that is further from it — a
/// blank frame, a placeholder, an opaque slab over glass — is a flicker.
pub(super) fn film_verdict(
    changes: &[f64],
    distances_to_final: &[f64],
    moving: bool,
) -> FilmVerdict {
    let Some(appeared) = changes
        .iter()
        .position(|percent| *percent >= FILM_APPEARANCE_PERCENT)
    else {
        return FilmVerdict::NothingAppeared;
    };
    let frames = if moving {
        distances_to_final
            .windows(2)
            .enumerate()
            .skip(appeared)
            .filter(|(_, pair)| pair[1] > pair[0] + FILM_RETREAT_DISTANCE)
            .map(|(index, pair)| (index + 2, pair[1]))
            .collect::<Vec<_>>()
    } else {
        changes
            .iter()
            .enumerate()
            .skip(appeared + 1)
            .filter(|(_, percent)| **percent >= FILM_FLICKER_PERCENT)
            .map(|(index, percent)| (index + 1, *percent))
            .collect()
    };
    if !frames.is_empty() {
        return FilmVerdict::Flickers {
            appeared: appeared + 1,
            frames,
        };
    }
    let settled = if moving {
        distances_to_final
            .iter()
            .position(|distance| *distance < FILM_RETREAT_DISTANCE)
            .unwrap_or(appeared)
    } else {
        appeared
    };
    FilmVerdict::Settled {
        appeared: appeared + 1,
        settled: settled.max(appeared) + 1,
    }
}

/// How far two images are apart: the mean difference of their colours, in percent of the largest
/// possible one. A count of changed pixels would grow while one surface fades out over another,
/// since both show at once, but this shrinks with every step of the fade.
pub(super) fn color_distance(image: &image::RgbaImage, other: &image::RgbaImage) -> f64 {
    if image.dimensions() != other.dimensions() {
        return 100.;
    }
    let raw = image.as_raw();
    let other_raw = other.as_raw();
    let row_bytes = image.width() as usize * 4;
    if row_bytes == 0 {
        return 0.;
    }
    let mut difference = 0u64;
    for (row, other_row) in raw
        .chunks_exact(row_bytes)
        .zip(other_raw.chunks_exact(row_bytes))
    {
        if row == other_row {
            continue;
        }
        for (first, second) in row.iter().zip(other_row) {
            difference += u64::from(first.abs_diff(*second));
        }
    }
    difference as f64 * 100. / (raw.len().max(1) as f64 * f64::from(u8::MAX))
}

pub(super) fn changed_pixels(previous: &image::RgbaImage, image: &image::RgbaImage) -> usize {
    if previous.dimensions() != image.dimensions() {
        return image.width() as usize * image.height() as usize;
    }
    let row_bytes = image.width() as usize * 4;
    if row_bytes == 0 {
        return 0;
    }
    let mut changed = 0;
    for (row, other_row) in previous
        .as_raw()
        .chunks_exact(row_bytes)
        .zip(image.as_raw().chunks_exact(row_bytes))
    {
        if row == other_row {
            continue;
        }
        for (before, after) in row.chunks_exact(4).zip(other_row.chunks_exact(4)) {
            if before[0].abs_diff(after[0]) > FILM_CHANGE_THRESHOLD
                || before[1].abs_diff(after[1]) > FILM_CHANGE_THRESHOLD
                || before[2].abs_diff(after[2]) > FILM_CHANGE_THRESHOLD
                || before[3].abs_diff(after[3]) > FILM_CHANGE_THRESHOLD
            {
                changed += 1;
            }
        }
    }
    changed
}

#[cfg(target_os = "macos")]
fn physical_footprint() -> Result<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: `proc_pid_rusage` fills a `rusage_info_v2` for the `RUSAGE_INFO_V2` flavor.
    let status = unsafe {
        libc::proc_pid_rusage(
            std::process::id() as libc::c_int,
            libc::RUSAGE_INFO_V2,
            usage.as_mut_ptr().cast(),
        )
    };
    anyhow::ensure!(status == 0, "proc_pid_rusage failed with {status}");
    // SAFETY: the call succeeded, so the struct is initialized.
    Ok(unsafe { usage.assume_init() }.ri_phys_footprint)
}

/// The resident set, the closest Linux has to the macOS footprint.
#[cfg(not(target_os = "macos"))]
fn physical_footprint() -> Result<u64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let kilobytes = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|value| {
            value
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()
        })
        .context("/proc/self/status has no VmRSS line")?;
    Ok(kilobytes * 1024)
}

#[cfg(test)]
mod film_tests {
    use super::*;

    #[test]
    fn a_still_surface_has_to_appear_in_its_final_form() {
        assert_eq!(
            film_verdict(&[0., 4., 0., 0.], &[4., 0., 0., 0.], false),
            FilmVerdict::Settled {
                appeared: 2,
                settled: 2
            }
        );
        assert_eq!(
            film_verdict(&[0., 4., 1., 0.], &[4., 1., 0., 0.], false),
            FilmVerdict::Flickers {
                appeared: 2,
                frames: vec![(3, 1.)]
            },
            "a still surface that changes after it appeared was not final"
        );
    }

    #[test]
    fn a_moving_surface_may_take_frames_but_never_moves_away_from_its_final_form() {
        assert_eq!(
            film_verdict(&[0., 4., 2., 1., 0.], &[6., 3., 1., 0., 0.], true),
            FilmVerdict::Settled {
                appeared: 2,
                settled: 4
            },
            "a fade comes closer to the final frame with every frame"
        );
        assert_eq!(
            film_verdict(&[0., 4., 5., 6., 0.], &[6., 3., 5., 0., 0.], true),
            FilmVerdict::Flickers {
                appeared: 2,
                frames: vec![(3, 5.)]
            },
            "a frame that is further from the final form than the one before is a flicker"
        );
    }

    #[test]
    fn a_fade_over_other_content_only_ever_comes_closer() {
        let text_at = |columns: &[u32], alpha: f64| {
            image::RgbaImage::from_fn(100, 10, |x, _| {
                let shade = if columns.contains(&x) {
                    (255. - 255. * alpha) as u8
                } else {
                    255
                };
                image::Rgba([shade, shade, shade, 255])
            })
        };
        // A panel's text goes while the editor's text comes in under it.
        let frame = |fade: f64| {
            let mut image = text_at(&[10, 11, 12], fade);
            for (x, y, pixel) in text_at(&[50, 51], 1. - fade).enumerate_pixels() {
                if pixel.0[0] < 255 {
                    image.put_pixel(x, y, *pixel);
                }
            }
            image
        };
        let last = frame(0.);
        let distances = [1., 0.8, 0.5, 0.2, 0.]
            .map(|fade| color_distance(&frame(fade), &last))
            .to_vec();
        assert!(
            distances.windows(2).all(|pair| pair[1] < pair[0]),
            "{distances:?}"
        );
        let blank = image::RgbaImage::from_pixel(100, 10, image::Rgba([0, 0, 0, 255]));
        assert!(color_distance(&blank, &last) > distances.first().copied().unwrap_or(100.));
    }

    #[test]
    fn a_film_where_nothing_changes_shows_nothing_appearing() {
        assert_eq!(
            film_verdict(&[0., 0.1, 0.], &[0., 0., 0.], true),
            FilmVerdict::NothingAppeared
        );
    }
}
