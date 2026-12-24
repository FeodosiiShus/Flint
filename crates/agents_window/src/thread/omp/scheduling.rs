//! omp's `/loop`, `/queue` and `/schedule`, which its terminal runs itself
//! (`interactive-mode.ts`, `loop-limit.ts`, `loop-condition.ts` and
//! `scheduled-prompts.ts`): Flint runs them over ACP the same way.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use chrono::{DateTime, Local, Utc};
use futures::{AsyncRead, AsyncReadExt as _, FutureExt, future::FusedFuture as _};
use gpui::{AppContext as _, Context, Task};

use super::super::{AgentThread, ThreadStatus};

/// How long the terminal waits after an answer before sending the loop's
/// prompt again, so that Esc can stop it in between.
pub const LOOP_DELAY: Duration = Duration::from_millis(800);
/// omp's `loop.conditionTimeoutMs`.
const CONDITION_TIMEOUT: Duration = Duration::from_secs(30);
/// How long after the condition's exit its output may still arrive.
const OUTPUT_GRACE: Duration = Duration::from_millis(500);
/// How much of each output is kept, in bytes.
const OUTPUT_KEPT: usize = 64 * 1024;
/// `/schedule reset` sends this long after the limit lifts.
const RESET_GRACE: Duration = Duration::from_secs(30);
/// How far ahead a scheduled time shows its weekday.
const SAME_DAY: Duration = Duration::from_secs(20 * 3600);
const PREVIEW_LENGTH: usize = 80;

const LOOP_USAGE: &str = "Usage: /loop [count|duration] [--while|--until '<command>'] [prompt]. Examples: /loop 10, /loop 10m, /loop 20 --until 'bun test' fix the failing tests.";
const QUEUE_USAGE: &str = "Usage: /queue <message> (or start a prompt with -> / =>)";
const SCHEDULE_USAGE: &str =
    "Usage: /schedule <2h30m|14:05|reset> <prompt>, /schedule [list] or /schedule cancel <id>|all";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopLimit {
    Iterations(u64),
    Duration(Duration),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopCondition {
    pub command: String,
    /// `--until`: the loop goes on while the command fails.
    pub until: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoopArguments {
    pub limit: Option<LoopLimit>,
    pub condition: Option<LoopCondition>,
    pub prompt: Option<String>,
}

fn time_unit(unit: &str) -> Option<u64> {
    match unit {
        "s" | "sec" | "secs" | "second" | "seconds" => Some(1),
        "m" | "min" | "mins" | "minute" | "minutes" => Some(60),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(3600),
        _ => None,
    }
}

fn split_first_word(text: &str) -> (&str, &str) {
    match text.find(char::is_whitespace) {
        Some(end) => (&text[..end], text[end..].trim()),
        None => (text, ""),
    }
}

/// `/loop`'s arguments, as `parseLoopArgs` reads them: an optional count or
/// duration, then `--while` or `--until` with a shell command, then the
/// prompt.
pub fn parse_loop_arguments(arguments: &str) -> Result<LoopArguments, String> {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return Ok(LoopArguments::default());
    }
    let (limit, rest) = take_loop_limit(trimmed)?;
    let (condition, rest) = take_loop_condition(&rest)?;
    Ok(LoopArguments {
        limit,
        condition,
        prompt: Some(rest).filter(|rest| !rest.is_empty()),
    })
}

fn take_loop_limit(input: &str) -> Result<(Option<LoopLimit>, String), String> {
    let (first, rest) = split_first_word(input);
    let token = first.to_lowercase();
    let starts_with_number = token
        .trim_start_matches(['+', '-'])
        .starts_with(|character: char| character.is_ascii_digit())
        && token.len() - token.trim_start_matches(['+', '-']).len() <= 1;
    if !starts_with_number {
        return Ok((None, input.to_string()));
    }
    if token.chars().all(|character| character.is_ascii_digit()) {
        let (unit, after_unit) = split_first_word(rest);
        if let Some(seconds) = time_unit(&unit.to_lowercase()) {
            let duration = positive(&token).ok_or("Loop duration must be positive.")?;
            let duration = duration
                .checked_mul(seconds)
                .ok_or("Loop duration is too long.")?;
            return Ok((
                Some(LoopLimit::Duration(Duration::from_secs(duration))),
                after_unit.to_string(),
            ));
        }
        let count = positive(&token).ok_or("Loop count must be a positive integer.")?;
        return Ok((Some(LoopLimit::Iterations(count)), rest.to_string()));
    }
    match compound_duration(&token) {
        Some(duration) => Ok((Some(LoopLimit::Duration(duration?)), rest.to_string())),
        None => Err(LOOP_USAGE.to_string()),
    }
}

fn positive(digits: &str) -> Option<u64> {
    digits.parse::<u64>().ok().filter(|amount| *amount > 0)
}

/// A token such as `10m` or `1h30m`; `None` when it does not look like one.
fn compound_duration(token: &str) -> Option<Result<Duration, String>> {
    let mut segments = Vec::new();
    let mut rest = token;
    while !rest.is_empty() {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let after_digits = &rest[digits..];
        let letters = after_digits.len()
            - after_digits
                .trim_start_matches(|c: char| c.is_ascii_lowercase())
                .len();
        if digits == 0 || letters == 0 {
            return None;
        }
        segments.push((&rest[..digits], &after_digits[..letters]));
        rest = &after_digits[letters..];
    }
    let mut total = 0u64;
    for (amount, unit) in segments {
        let Some(seconds) = time_unit(unit) else {
            return Some(Err(
                "Loop duration unit must be seconds, minutes, or hours.".to_string(),
            ));
        };
        let Some(amount) = positive(amount) else {
            return Some(Err("Loop duration must be positive.".to_string()));
        };
        let Some(amount) = amount.checked_mul(seconds) else {
            return Some(Err("Loop duration is too long.".to_string()));
        };
        let Some(next) = total.checked_add(amount) else {
            return Some(Err("Loop duration is too long.".to_string()));
        };
        total = next;
    }
    Some(Ok(Duration::from_secs(total)))
}

fn take_loop_condition(input: &str) -> Result<(Option<LoopCondition>, String), String> {
    let mut rest = input.trim().to_string();
    let mut condition = None;
    while rest.starts_with("--") {
        let name_length = 2 + rest[2..]
            .find(|c: char| !(c.is_ascii_lowercase() || c == '-'))
            .unwrap_or(rest.len() - 2);
        let name = &rest[..name_length];
        let next = rest[name_length..].chars().next();
        let known = matches!(next, None | Some('=')) || next.is_some_and(char::is_whitespace);
        let until = match name {
            "--while" if known => false,
            "--until" if known => true,
            _ => {
                let shown = if name.len() > 2 && known {
                    name.to_string()
                } else {
                    split_first_word(&rest).0.to_string()
                };
                return Err(format!("Unknown /loop flag {shown}. {LOOP_USAGE}"));
            }
        };
        if condition.is_some() {
            return Err("Use only one of --while or --until.".to_string());
        }
        let after_name = &rest[name_length..];
        let value_text = after_name.strip_prefix('=').unwrap_or(after_name);
        let needs_command = || {
            format!(
                "{name} needs a shell command. Quote it when it contains spaces: /loop {name} 'bun test'."
            )
        };
        if value_text.trim().starts_with('-') {
            return Err(needs_command());
        }
        match read_shell_word(value_text) {
            None => return Err(needs_command()),
            Some(Err(())) => return Err(format!("{name} has an unterminated quote.")),
            Some(Ok((value, after))) => {
                if value.trim().is_empty() {
                    return Err(needs_command());
                }
                condition = Some(LoopCondition {
                    command: value.trim().to_string(),
                    until,
                });
                rest = after;
            }
        }
    }
    Ok((condition, rest))
}

/// One shell word from the start of `text`, as omp's `readShellWord` reads
/// it: `None` when there is none, an error for an unclosed quote.
pub fn read_shell_word(text: &str) -> Option<Result<(String, String), ()>> {
    let text = text.trim_start_matches([' ', '\t', '\n', '\r']);
    if text.is_empty() {
        return None;
    }
    let mut value = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut characters = text.char_indices().peekable();
    let mut end = text.len();
    while let Some((index, character)) = characters.next() {
        if in_single {
            if character == '\'' {
                in_single = false;
            } else {
                value.push(character);
            }
            continue;
        }
        if in_double {
            if character == '\\'
                && let Some((_, next)) = characters.peek().copied()
                && matches!(next, '"' | '\\' | '$' | '`')
            {
                value.push(next);
                characters.next();
                continue;
            }
            if character == '"' {
                in_double = false;
            } else {
                value.push(character);
            }
            continue;
        }
        match character {
            '\'' => in_single = true,
            '"' => in_double = true,
            '\\' if characters.peek().is_some() => {
                if let Some((_, next)) = characters.next() {
                    value.push(next);
                }
            }
            ' ' | '\t' | '\n' | '\r' => {
                end = index;
                break;
            }
            _ => value.push(character),
        }
    }
    if in_single || in_double {
        return Some(Err(()));
    }
    Some(Ok((value, text[end..].trim().to_string())))
}

/// How a `--while`/`--until` command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionExit {
    Exited { code: Option<i32>, output: String },
    TimedOut,
}

/// Runs a loop's condition command; tests answer without a shell.
pub type ConditionRunner = Arc<dyn Fn(&str, &Path) -> Result<ConditionExit> + Send + Sync>;

// It blocks a background thread, off GPUI's executor.
#[allow(clippy::disallowed_methods)]
fn run_condition_in_shell(command: &str, directory: &Path) -> Result<ConditionExit> {
    let mut shell = util::command::new_std_command("sh");
    shell.arg("-c").arg(command).current_dir(directory);
    let mut child =
        util::process::Child::spawn(shell, Stdio::null(), Stdio::piped(), Stdio::piped())
            .with_context(|| format!("starting {command}"))?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let (mut output, mut errors) = (Vec::new(), Vec::new());
    let status = smol::block_on(async {
        let reading = async {
            futures::join!(
                read_beginning(stdout, &mut output),
                read_beginning(stderr, &mut errors)
            )
        }
        .fuse();
        let exit = child.status().fuse();
        let timeout = FutureExt::fuse(smol::Timer::after(CONDITION_TIMEOUT));
        futures::pin_mut!(reading, exit, timeout);
        let status = loop {
            futures::select_biased! {
                status = exit => break Some(status?),
                _ = reading => {}
                _ = timeout => break None,
            }
        };
        if status.is_none() {
            child.kill()?;
            exit.await?;
        } else if !reading.is_terminated() {
            // A job the condition left in the background keeps its output
            // open. The next iteration would start another, so it goes.
            let grace = FutureExt::fuse(smol::Timer::after(OUTPUT_GRACE));
            futures::pin_mut!(grace);
            futures::select_biased! {
                _ = reading => {}
                _ = grace => child.kill()?,
            }
        }
        anyhow::Ok(status)
    })?;
    Ok(match status {
        Some(status) => {
            output.extend(errors);
            ConditionExit::Exited {
                code: status.code(),
                output: String::from_utf8_lossy(&output).into_owned(),
            }
        }
        None => ConditionExit::TimedOut,
    })
}

/// Reads `source` to its end, so that its writer never waits, and keeps what
/// a notice can use of it.
async fn read_beginning(source: Option<impl AsyncRead + Unpin>, kept: &mut Vec<u8>) {
    let Some(mut source) = source else {
        return;
    };
    let mut buffer = [0; 8192];
    loop {
        match source.read(&mut buffer).await {
            Ok(0) => return,
            Ok(count) => {
                let room = OUTPUT_KEPT.saturating_sub(kept.len());
                kept.extend(buffer.iter().take(count.min(room)));
            }
            Err(error) => {
                log::warn!("reading a loop condition's output: {error}");
                return;
            }
        }
    }
}

fn quote_command(command: &str) -> String {
    format!("`{}`", preview(command))
}

fn preview(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > PREVIEW_LENGTH {
        let mut cut = line.chars().take(PREVIEW_LENGTH - 1).collect::<String>();
        cut.push('…');
        cut
    } else {
        line
    }
}

/// Whether the loop goes on after its condition ran, or the notice that
/// ends it.
pub fn condition_verdict(
    condition: &LoopCondition,
    exit: &Result<ConditionExit>,
) -> Result<(), String> {
    let command = quote_command(&condition.command);
    match exit {
        Err(error) => Err(format!(
            "Loop condition {command} could not run: {}. Loop mode disabled.",
            preview(&format!("{error:#}"))
        )),
        Ok(ConditionExit::TimedOut) => Err(format!(
            "Loop condition {command} timed out after {}s. Loop mode disabled.",
            CONDITION_TIMEOUT.as_secs()
        )),
        Ok(ConditionExit::Exited { code: Some(0), .. }) if !condition.until => Ok(()),
        Ok(ConditionExit::Exited { code: Some(0), .. }) => Err(format!(
            "Loop condition {command} is now satisfied. Loop mode disabled."
        )),
        Ok(ConditionExit::Exited { code: Some(1), .. }) if condition.until => Ok(()),
        Ok(ConditionExit::Exited { code: Some(1), .. }) => Err(format!(
            "Loop condition {command} no longer holds. Loop mode disabled."
        )),
        Ok(ConditionExit::Exited { code, output }) => {
            let status = match code {
                Some(code) => format!("exit {code}"),
                None => "no exit status".to_string(),
            };
            let detail = output
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| format!(": {}", preview(line)))
                .unwrap_or_default();
            Err(format!(
                "Loop condition {command} failed ({status}){detail}. Loop mode disabled."
            ))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoopBudget {
    Iterations { initial: u64, remaining: u64 },
    Until { deadline: Instant, length: Duration },
}

impl LoopBudget {
    fn new(limit: LoopLimit, now: Instant) -> Self {
        match limit {
            LoopLimit::Iterations(count) => LoopBudget::Iterations {
                initial: count,
                remaining: count,
            },
            LoopLimit::Duration(length) => LoopBudget::Until {
                deadline: now.checked_add(length).unwrap_or(now),
                length,
            },
        }
    }

    fn is_exhausted(&self, now: Instant) -> bool {
        match self {
            LoopBudget::Iterations { remaining, .. } => *remaining == 0,
            LoopBudget::Until { deadline, .. } => now >= *deadline,
        }
    }

    fn consume(&mut self, now: Instant) -> bool {
        match self {
            LoopBudget::Iterations { remaining, .. } => {
                if *remaining == 0 {
                    return false;
                }
                *remaining -= 1;
                true
            }
            LoopBudget::Until { deadline, .. } => now < *deadline,
        }
    }

    fn describe(&self) -> String {
        match self {
            LoopBudget::Iterations { initial, remaining } => format!(
                "{remaining} of {initial} {} remaining",
                if *initial == 1 {
                    "iteration"
                } else {
                    "iterations"
                }
            ),
            LoopBudget::Until { length, .. } => {
                let seconds = length.as_secs();
                let (amount, unit) = if seconds % 3600 == 0 {
                    (seconds / 3600, "hour")
                } else if seconds % 60 == 0 {
                    (seconds / 60, "minute")
                } else {
                    (seconds, "second")
                };
                format!(
                    "{amount} {unit}{} limit",
                    if amount == 1 { "" } else { "s" }
                )
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledPrompt {
    pub id: u64,
    pub text: String,
    pub due: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleCommand {
    List,
    Cancel(String),
    Add { when: String, text: String },
}

pub fn parse_schedule_command(arguments: &str) -> ScheduleCommand {
    let trimmed = arguments.trim();
    let (head, rest) = split_first_word(trimmed);
    if head.is_empty() || head.eq_ignore_ascii_case("list") {
        ScheduleCommand::List
    } else if head.eq_ignore_ascii_case("cancel") {
        ScheduleCommand::Cancel(rest.to_string())
    } else {
        ScheduleCommand::Add {
            when: head.to_string(),
            text: rest.to_string(),
        }
    }
}

/// When `/schedule <when>` sends, as `resolveScheduleWhen` reads it: a
/// duration (`2h30m`), the next time the clock shows a time (`14:05`,
/// `2pm`), or `reset` for when the rate limit lifts.
pub fn resolve_schedule_time(
    when: &str,
    now: DateTime<Local>,
    reset_at: Option<DateTime<Utc>>,
) -> Result<DateTime<Utc>, String> {
    let token = when.trim().to_lowercase();
    if token == "reset" || token == "limit" {
        return match reset_at.filter(|reset_at| *reset_at > now.with_timezone(&Utc)) {
            Some(reset_at) => Ok(reset_at + chrono::Duration::from_std(RESET_GRACE).unwrap_or_default()),
            None => Err("omp does not know when the current provider's rate limit resets. Use a duration (2h30m) or a clock time (14:05).".to_string()),
        };
    }
    if let Some(seconds) = schedule_duration(&token) {
        if seconds == 0 {
            return Err("A duration must be longer than zero.".to_string());
        }
        let delta = chrono::Duration::from_std(Duration::from_secs(seconds))
            .map_err(|_| "That time is too far in the future.".to_string())?;
        return now
            .with_timezone(&Utc)
            .checked_add_signed(delta)
            .ok_or_else(|| "That time is too far in the future.".to_string());
    }
    if let Some((hour, minute, meridiem)) = schedule_clock(&token)
        && (minute.is_some() || meridiem.is_some())
    {
        let invalid = || format!("\"{when}\" is not a valid clock time.");
        let mut hour = hour;
        if let Some(meridiem) = meridiem {
            if !(1..=12).contains(&hour) {
                return Err(invalid());
            }
            hour = hour % 12 + if meridiem == "pm" { 12 } else { 0 };
        }
        let minute = minute.unwrap_or(0);
        if hour > 23 || minute > 59 {
            return Err(invalid());
        }
        let mut date = now.date_naive();
        for _ in 0..3 {
            let at = date
                .and_hms_opt(hour, minute, 0)
                .and_then(|at| at.and_local_timezone(Local).earliest());
            if let Some(at) = at
                && at > now
            {
                return Ok(at.with_timezone(&Utc));
            }
            date = date.succ_opt().ok_or_else(invalid)?;
        }
        return Err(invalid());
    }
    Err(format!(
        "Unknown time \"{when}\". Use a duration (2h30m), a clock time (14:05) or reset."
    ))
}

/// `^(?:(\d+)d)?(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s)?$`, in seconds.
fn schedule_duration(token: &str) -> Option<u64> {
    if token.is_empty() {
        return None;
    }
    let mut rest = token;
    let mut total = 0u64;
    for (unit, seconds) in [('d', 86_400u64), ('h', 3600), ('m', 60), ('s', 1)] {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 && rest[digits..].starts_with(unit) {
            total = total.checked_add(rest[..digits].parse::<u64>().ok()?.checked_mul(seconds)?)?;
            rest = &rest[digits + 1..];
        }
    }
    rest.is_empty().then_some(total)
}

/// `^(\d{1,2})(?::(\d{2}))?\s*(am|pm)?$`.
fn schedule_clock(token: &str) -> Option<(u32, Option<u32>, Option<&str>)> {
    let digits = token.len() - token.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if !(1..=2).contains(&digits) {
        return None;
    }
    let hour = token[..digits].parse().ok()?;
    let mut rest = &token[digits..];
    let mut minute = None;
    if let Some(after) = rest.strip_prefix(':') {
        let minute_digits = after.get(..2)?;
        if !minute_digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        minute = Some(minute_digits.parse().ok()?);
        rest = &after[2..];
    }
    let rest = rest.trim_start();
    let meridiem = match rest {
        "" => None,
        "am" | "pm" => Some(rest),
        _ => return None,
    };
    Some((hour, minute, meridiem))
}

/// Whole minutes above one, whole seconds below, as omp counts down.
pub fn countdown(remaining: Duration) -> String {
    let milliseconds = u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX);
    if milliseconds >= 60_000 {
        let minutes = milliseconds.div_ceil(60_000);
        let (days, hours, minutes) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
        if days > 0 {
            if hours > 0 {
                format!("{days}d{hours}h")
            } else {
                format!("{days}d")
            }
        } else if hours > 0 {
            if minutes > 0 {
                format!("{hours}h{minutes}m")
            } else {
                format!("{hours}h")
            }
        } else {
            format!("{minutes}m")
        }
    } else {
        format!("{}s", milliseconds.div_ceil(1000))
    }
}

fn clock_label(due: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let local = due.with_timezone(&Local);
    if (due - now).to_std().unwrap_or_default() > SAME_DAY {
        local.format("%a %H:%M").to_string()
    } else {
        local.format("%H:%M").to_string()
    }
}

fn when_label(prompt: &ScheduledPrompt, now: DateTime<Utc>) -> String {
    match (prompt.due - now).to_std() {
        Ok(remaining) if !remaining.is_zero() => format!(
            "{} (in {})",
            clock_label(prompt.due, now),
            countdown(remaining)
        ),
        _ => "sending".to_string(),
    }
}

/// `/schedule`'s list.
pub fn format_schedule_list(prompts: &[ScheduledPrompt], now: DateTime<Utc>) -> String {
    if prompts.is_empty() {
        return "No scheduled prompts. Schedule one with /schedule <2h30m|14:05|reset> <prompt>."
            .to_string();
    }
    let mut lines = prompts
        .iter()
        .map(|prompt| {
            format!(
                "#{}  {}  {}",
                prompt.id,
                when_label(prompt, now),
                preview(&prompt.text)
            )
        })
        .collect::<Vec<_>>();
    lines.push(String::new());
    lines.push("Cancel one with /schedule cancel <id>, or all with /schedule cancel all.".into());
    lines.join("\n")
}

/// The loop and the scheduled prompts of one session.
pub struct SchedulingState {
    pub loop_enabled: bool,
    pub loop_paused: bool,
    pub loop_prompt: Option<String>,
    loop_budget: Option<LoopBudget>,
    pub loop_condition: Option<LoopCondition>,
    pub scheduled: Vec<ScheduledPrompt>,
    next_scheduled_id: u64,
    pub condition_runner: ConditionRunner,
    _loop_timer: Task<()>,
    _schedule_timer: Task<()>,
}

impl Default for SchedulingState {
    fn default() -> Self {
        Self {
            loop_enabled: false,
            loop_paused: false,
            loop_prompt: None,
            loop_budget: None,
            loop_condition: None,
            scheduled: Vec::new(),
            next_scheduled_id: 1,
            condition_runner: Arc::new(run_condition_in_shell),
            _loop_timer: Task::ready(()),
            _schedule_timer: Task::ready(()),
        }
    }
}

impl SchedulingState {
    /// The loop's state as omp's status line shows it.
    pub fn loop_status(&self) -> Option<String> {
        if !self.loop_enabled {
            return None;
        }
        let state = if self.loop_paused {
            "paused"
        } else if self.loop_prompt.is_some() {
            "running"
        } else {
            "waiting for a prompt"
        };
        let mut status = format!("Loop {state}");
        if let Some(budget) = &self.loop_budget {
            status.push_str(&format!(" · {}", budget.describe()));
        }
        if let Some(condition) = &self.loop_condition {
            status.push_str(&format!(
                " · {} {} succeeds",
                if condition.until { "until" } else { "while" },
                quote_command(&condition.command)
            ));
        }
        Some(status)
    }

    /// The scheduled prompts as omp's status line shows them.
    pub fn schedule_status(&self, now: DateTime<Utc>) -> Option<String> {
        let next = self.scheduled.first()?;
        let when = when_label(next, now);
        Some(if self.scheduled.len() == 1 {
            format!("Scheduled {when}")
        } else {
            format!("{} scheduled · next {when}", self.scheduled.len())
        })
    }
}

impl AgentThread {
    pub(super) fn run_omp_schedule_command(
        &mut self,
        name: &str,
        arguments: &str,
        cx: &mut Context<Self>,
    ) {
        match name {
            "loop" => self.run_loop_command(arguments, cx),
            "queue" => self.run_queue_command(arguments, cx),
            _ => self.run_schedule_command(arguments, cx),
        }
    }

    fn run_loop_command(&mut self, arguments: &str, cx: &mut Context<Self>) {
        let parsed = match parse_loop_arguments(arguments) {
            Ok(parsed) => parsed,
            Err(error) => {
                self.push_notice(error, true);
                return;
            }
        };
        let scheduling = &mut self.omp.scheduling;
        if scheduling.loop_enabled {
            // `/loop <prompt>` on a running loop replaces its prompt; a bare
            // `/loop` turns it off.
            match parsed.prompt {
                Some(prompt) => {
                    scheduling.loop_prompt = Some(prompt.clone());
                    scheduling.loop_paused = false;
                    self.send(prompt, cx);
                }
                None => self.disable_omp_loop("Loop mode disabled."),
            }
            return;
        }
        let now = cx.background_executor().now();
        if let Some(LoopLimit::Duration(length)) = parsed.limit
            && now.checked_add(length).is_none()
        {
            self.push_notice("Loop duration is too long.", true);
            return;
        }
        scheduling.loop_enabled = true;
        scheduling.loop_paused = false;
        scheduling.loop_prompt = None;
        scheduling.loop_budget = parsed.limit.map(|limit| LoopBudget::new(limit, now));
        scheduling.loop_condition = parsed.condition;
        self.push_notice("Loop mode enabled.", false);
        if let Some(prompt) = parsed.prompt {
            self.send(prompt, cx);
        }
    }

    pub(in crate::thread) fn disable_omp_loop(&mut self, notice: &str) {
        let scheduling = &mut self.omp.scheduling;
        let was_enabled = scheduling.loop_enabled;
        scheduling.loop_enabled = false;
        scheduling.loop_paused = false;
        scheduling.loop_prompt = None;
        scheduling.loop_budget = None;
        scheduling.loop_condition = None;
        scheduling._loop_timer = Task::ready(());
        if was_enabled {
            self.push_notice(notice.to_string(), false);
        }
    }

    /// A message typed while the loop waits for one becomes its prompt.
    pub(in crate::thread) fn capture_omp_loop_prompt(&mut self, text: &str) {
        let scheduling = &mut self.omp.scheduling;
        if scheduling.loop_enabled && scheduling.loop_prompt.is_none() {
            scheduling.loop_prompt = Some(text.to_string());
            scheduling.loop_paused = false;
        }
    }

    /// Esc: the loop stays on, without its prompt, until the next message.
    /// Returns whether there was a loop to pause.
    pub fn pause_omp_loop(&mut self) -> bool {
        let scheduling = &mut self.omp.scheduling;
        if !scheduling.loop_enabled || scheduling.loop_paused {
            return false;
        }
        scheduling.loop_prompt = None;
        scheduling.loop_paused = true;
        scheduling._loop_timer = Task::ready(());
        true
    }

    /// After an answer, sends the loop's prompt again once [`LOOP_DELAY`]
    /// has passed.
    pub(in crate::thread) fn schedule_omp_loop(&mut self, cx: &mut Context<Self>) {
        let scheduling = &self.omp.scheduling;
        if !scheduling.loop_enabled || scheduling.loop_paused {
            return;
        }
        let Some(prompt) = scheduling.loop_prompt.clone() else {
            return;
        };
        self.omp.scheduling._loop_timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOP_DELAY).await;
            this.update(cx, |this, cx| this.run_loop_iteration(prompt, cx))
                .ok();
        });
    }

    fn run_loop_iteration(&mut self, prompt: String, cx: &mut Context<Self>) {
        let scheduling = &self.omp.scheduling;
        if !scheduling.loop_enabled || scheduling.loop_prompt.as_ref() != Some(&prompt) {
            return;
        }
        if self.status != ThreadStatus::Idle {
            self.schedule_omp_loop(cx);
            return;
        }
        let now = cx.background_executor().now();
        if scheduling
            .loop_budget
            .is_some_and(|budget| budget.is_exhausted(now))
        {
            self.disable_omp_loop("Loop limit reached. Loop mode disabled.");
            cx.notify();
            return;
        }
        let Some(condition) = scheduling.loop_condition.clone() else {
            self.submit_loop_prompt(prompt, cx);
            return;
        };
        let runner = scheduling.condition_runner.clone();
        let directory: PathBuf = self.directory.clone();
        self.omp.scheduling._loop_timer = cx.spawn(async move |this, cx| {
            let exit = cx
                .background_spawn({
                    let command = condition.command.clone();
                    async move { runner(&command, &directory) }
                })
                .await;
            this.update(cx, |this, cx| {
                let scheduling = &this.omp.scheduling;
                if !scheduling.loop_enabled || scheduling.loop_prompt.as_ref() != Some(&prompt) {
                    return;
                }
                match condition_verdict(&condition, &exit) {
                    Ok(()) if this.status != ThreadStatus::Idle => this.schedule_omp_loop(cx),
                    Ok(()) => this.submit_loop_prompt(prompt, cx),
                    Err(notice) => {
                        this.disable_omp_loop(&notice);
                        cx.notify();
                    }
                }
            })
            .ok();
        });
    }

    fn submit_loop_prompt(&mut self, prompt: String, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(budget) = self.omp.scheduling.loop_budget.as_mut()
            && !budget.consume(now)
        {
            self.disable_omp_loop("Loop limit reached. Loop mode disabled.");
            cx.notify();
            return;
        }
        self.send(prompt, cx);
    }

    fn run_queue_command(&mut self, message: &str, cx: &mut Context<Self>) {
        if message.is_empty() {
            self.push_notice(QUEUE_USAGE, false);
            return;
        }
        self.send_follow_up(message.to_string(), cx);
    }

    fn run_schedule_command(&mut self, arguments: &str, cx: &mut Context<Self>) {
        let now = Utc::now();
        match parse_schedule_command(arguments) {
            ScheduleCommand::List => {
                let list = format_schedule_list(&self.omp.scheduling.scheduled, now);
                self.push_notice(list, false);
            }
            ScheduleCommand::Cancel(target) => {
                let reply = self.cancel_scheduled(&target);
                self.push_notice(reply, false);
                self.arm_schedule(cx);
            }
            ScheduleCommand::Add { text, .. } if text.is_empty() => self.push_notice(
                format!(
                    "Write the prompt after the time, on the same or following lines. {SCHEDULE_USAGE}"
                ),
                true,
            ),
            ScheduleCommand::Add { when, text } => {
                let reset_at = self.rate_limit_reset_at(now);
                match resolve_schedule_time(&when, now.with_timezone(&Local), reset_at) {
                    Ok(due) => {
                        let scheduling = &mut self.omp.scheduling;
                        let prompt = ScheduledPrompt {
                            id: scheduling.next_scheduled_id,
                            text,
                            due,
                        };
                        scheduling.next_scheduled_id += 1;
                        let confirmation = format!(
                            "Scheduled prompt #{} for {}.",
                            prompt.id,
                            when_label(&prompt, now)
                        );
                        scheduling.scheduled.push(prompt);
                        scheduling
                            .scheduled
                            .sort_by(|a, b| a.due.cmp(&b.due).then(a.id.cmp(&b.id)));
                        self.push_notice(confirmation, false);
                        self.arm_schedule(cx);
                    }
                    Err(error) => self.push_notice(error, true),
                }
            }
        }
    }

    fn cancel_scheduled(&mut self, target: &str) -> String {
        let scheduled = &mut self.omp.scheduling.scheduled;
        let target = target.trim().trim_start_matches('#');
        if target.eq_ignore_ascii_case("all") {
            let count = scheduled.len();
            scheduled.clear();
            return match count {
                0 => "No scheduled prompts to cancel.".to_string(),
                1 => "Cancelled 1 scheduled prompt.".to_string(),
                _ => format!("Cancelled {count} scheduled prompts."),
            };
        }
        let Ok(id) = target.parse::<u64>() else {
            return "Usage: /schedule cancel <id>|all".to_string();
        };
        let count = scheduled.len();
        scheduled.retain(|prompt| prompt.id != id);
        if scheduled.len() == count {
            format!("No scheduled prompt #{id}; /schedule lists them.")
        } else {
            format!("Cancelled scheduled prompt #{id}.")
        }
    }

    /// When omp's numbers say the model's account can send again: the last
    /// exhausted window's reset, otherwise the soonest one.
    fn rate_limit_reset_at(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let (provider, model) = self.model_route()?;
        let report = crate::usage::omp_quota(self.quota_reports.as_ref()?, provider, model, now)?;
        let upcoming = report
            .windows
            .iter()
            .filter_map(|window| Some((window.used_percent, window.resets_at?)))
            .filter(|(_, resets_at)| *resets_at > now);
        let mut blocked = None;
        let mut soonest = None;
        for (used_percent, resets_at) in upcoming {
            if used_percent >= 100. {
                blocked = blocked.max(Some(resets_at));
            } else if soonest.is_none_or(|soonest| resets_at < soonest) {
                soonest = Some(resets_at);
            }
        }
        blocked.or(soonest)
    }

    /// Waits for the next scheduled prompt and sends it, queued behind a
    /// running turn.
    pub(in crate::thread) fn arm_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.omp.scheduling.scheduled.first() else {
            self.omp.scheduling._schedule_timer = Task::ready(());
            return;
        };
        let delay = (next.due - Utc::now()).to_std().unwrap_or_default();
        self.omp.scheduling._schedule_timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                // Nothing can be sent from here; picking the session up arms this again.
                if this.omp.in_terminal {
                    return;
                }
                let now = Utc::now();
                let due = this
                    .omp
                    .scheduling
                    .scheduled
                    .iter()
                    .take_while(|prompt| prompt.due <= now)
                    .count();
                let sent = this
                    .omp
                    .scheduling
                    .scheduled
                    .drain(..due)
                    .collect::<Vec<_>>();
                for prompt in sent {
                    this.send_follow_up(prompt.text, cx);
                }
                this.arm_schedule(cx);
                cx.notify();
            })
            .ok();
        });
    }

    pub fn take_schedule(&mut self, cx: &mut Context<Self>) -> Vec<ScheduledPrompt> {
        self.omp.scheduling._schedule_timer = Task::ready(());
        let schedule = std::mem::take(&mut self.omp.scheduling.scheduled);
        self.publish(cx);
        schedule
    }

    pub fn inherit_schedule(&mut self, schedule: Vec<ScheduledPrompt>, cx: &mut Context<Self>) {
        if schedule.is_empty() {
            return;
        }
        let scheduling = &mut self.omp.scheduling;
        if let Some(largest) = schedule.iter().map(|prompt| prompt.id).max() {
            scheduling.next_scheduled_id =
                scheduling.next_scheduled_id.max(largest.saturating_add(1));
        }
        scheduling.scheduled.extend(schedule);
        scheduling
            .scheduled
            .sort_by(|a, b| a.due.cmp(&b.due).then(a.id.cmp(&b.id)));
        self.arm_schedule(cx);
        self.publish(cx);
        cx.notify();
    }

    /// A message for after the agent yields, as Ctrl+Enter sends it in the
    /// terminal: omp holds it as a follow-up, other agents get it once the
    /// turn ends.
    pub fn send_follow_up(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if !self.is_in_turn() {
            self.send(text, cx);
            return;
        }
        let message = self.message_with_images(text);
        if self.harness == crate::harness::Harness::Omp
            && self.supports_steering
            && self.turn_takes_messages()
        {
            self.show_user_message(&message, cx);
            self.steer(message, "followUp", cx);
        } else {
            self.queue.push(message);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    fn limit(arguments: &str) -> Result<LoopArguments, String> {
        parse_loop_arguments(arguments)
    }

    #[test]
    fn loop_counts_durations_and_prompts_read_as_omp_reads_them() {
        assert_eq!(limit(""), Ok(LoopArguments::default()));
        assert_eq!(
            limit("10"),
            Ok(LoopArguments {
                limit: Some(LoopLimit::Iterations(10)),
                ..LoopArguments::default()
            })
        );
        assert_eq!(
            limit("10m").map(|parsed| parsed.limit),
            Ok(Some(LoopLimit::Duration(Duration::from_secs(600))))
        );
        assert_eq!(
            limit("1h30m go").map(|parsed| (parsed.limit, parsed.prompt)),
            Ok((
                Some(LoopLimit::Duration(Duration::from_secs(5400))),
                Some("go".to_string())
            ))
        );
        assert_eq!(
            limit("5 minutes fix it").map(|parsed| (parsed.limit, parsed.prompt)),
            Ok((
                Some(LoopLimit::Duration(Duration::from_secs(300))),
                Some("fix it".to_string())
            ))
        );
        assert_eq!(
            limit("20 --until 'bun test' fix the failing tests"),
            Ok(LoopArguments {
                limit: Some(LoopLimit::Iterations(20)),
                condition: Some(LoopCondition {
                    command: "bun test".to_string(),
                    until: true
                }),
                prompt: Some("fix the failing tests".to_string()),
            })
        );
        assert_eq!(
            limit("--while=\"make check\" keep going").map(|parsed| parsed.condition),
            Ok(Some(LoopCondition {
                command: "make check".to_string(),
                until: false
            }))
        );
        assert_eq!(
            limit("fix the tests").map(|parsed| parsed.prompt),
            Ok(Some("fix the tests".to_string()))
        );
    }

    #[test]
    fn bad_loop_arguments_give_omps_messages() {
        assert_eq!(
            limit("0"),
            Err("Loop count must be a positive integer.".into())
        );
        assert_eq!(
            limit("0 minutes"),
            Err("Loop duration must be positive.".into())
        );
        assert_eq!(
            limit("10w"),
            Err("Loop duration unit must be seconds, minutes, or hours.".into())
        );
        assert_eq!(
            limit("10m0s"),
            Err("Loop duration must be positive.".into())
        );
        assert_eq!(limit("-3"), Err(LOOP_USAGE.into()));
        assert_eq!(limit("1.5"), Err(LOOP_USAGE.into()));
        assert_eq!(
            limit("--while true --until false"),
            Err("Use only one of --while or --until.".into())
        );
        assert_eq!(
            limit("--until"),
            Err("--until needs a shell command. Quote it when it contains spaces: /loop --until 'bun test'.".into())
        );
        assert_eq!(
            limit("--until --x"),
            Err("--until needs a shell command. Quote it when it contains spaces: /loop --until 'bun test'.".into())
        );
        assert_eq!(
            limit("--until 'bun test"),
            Err("--until has an unterminated quote.".into())
        );
        assert_eq!(
            limit("--forever go"),
            Err(format!("Unknown /loop flag --forever. {LOOP_USAGE}"))
        );
    }

    #[test]
    fn shell_words_join_quoted_runs() {
        assert_eq!(
            read_shell_word("  a\"b c\"d rest "),
            Some(Ok(("ab cd".to_string(), "rest".to_string())))
        );
        assert_eq!(
            read_shell_word(r#""say \"hi\"" x"#),
            Some(Ok((r#"say "hi""#.to_string(), "x".to_string())))
        );
        assert_eq!(
            read_shell_word(r"a\ b"),
            Some(Ok(("a b".to_string(), String::new())))
        );
        assert_eq!(read_shell_word("   "), None);
        assert_eq!(read_shell_word("'open"), Some(Err(())));
    }

    #[test]
    fn conditions_go_on_stop_or_break_by_exit_code() {
        let until = LoopCondition {
            command: "bun test".to_string(),
            until: true,
        };
        let exit = |code: i32, output: &str| {
            Ok(ConditionExit::Exited {
                code: Some(code),
                output: output.to_string(),
            })
        };
        assert_eq!(condition_verdict(&until, &exit(1, "")), Ok(()));
        assert_eq!(
            condition_verdict(&until, &exit(0, "")),
            Err("Loop condition `bun test` is now satisfied. Loop mode disabled.".into())
        );
        let condition = LoopCondition {
            until: false,
            ..until
        };
        assert_eq!(condition_verdict(&condition, &exit(0, "")), Ok(()));
        assert_eq!(
            condition_verdict(&condition, &exit(1, "")),
            Err("Loop condition `bun test` no longer holds. Loop mode disabled.".into())
        );
        assert_eq!(
            condition_verdict(&condition, &exit(127, "\n  sh: bun: not found\nmore")),
            Err("Loop condition `bun test` failed (exit 127): sh: bun: not found. Loop mode disabled.".into())
        );
        assert_eq!(
            condition_verdict(&condition, &Ok(ConditionExit::TimedOut)),
            Err("Loop condition `bun test` timed out after 30s. Loop mode disabled.".into())
        );
    }

    #[test]
    fn the_shell_runs_conditions_in_the_folder() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("marker"), "").unwrap();
        assert_eq!(
            run_condition_in_shell("test -f marker", directory.path()).unwrap(),
            ConditionExit::Exited {
                code: Some(0),
                output: String::new()
            }
        );
        assert!(matches!(
            run_condition_in_shell("echo nope; exit 3", directory.path()).unwrap(),
            ConditionExit::Exited { code: Some(3), output } if output == "nope\n"
        ));
    }

    #[test]
    fn a_condition_that_prints_a_lot_does_not_hang() {
        let started = Instant::now();
        let exit = run_condition_in_shell(
            "head -c 1000000 /dev/zero; head -c 1000000 /dev/zero >&2; exit 4",
            Path::new("/"),
        )
        .unwrap();
        assert!(
            matches!(exit, ConditionExit::Exited { code: Some(4), .. }),
            "{exit:?}"
        );
        assert!(started.elapsed() < CONDITION_TIMEOUT);
    }

    #[test]
    fn a_condition_ends_although_its_background_job_goes_on() {
        let started = Instant::now();
        let exit = run_condition_in_shell("sleep 60 & echo ready", Path::new("/")).unwrap();
        assert!(
            matches!(&exit, ConditionExit::Exited { code: Some(0), output } if output == "ready\n"),
            "{exit:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn budgets_count_down_and_describe_themselves() {
        let start = Instant::now();
        let mut budget = LoopBudget::new(LoopLimit::Iterations(2), start);
        assert_eq!(budget.describe(), "2 of 2 iterations remaining");
        assert!(budget.consume(start));
        assert!(budget.consume(start));
        assert!(budget.is_exhausted(start));
        assert!(!budget.consume(start));
        let budget = LoopBudget::new(LoopLimit::Duration(Duration::from_secs(600)), start);
        assert_eq!(budget.describe(), "10 minutes limit");
        assert!(!budget.is_exhausted(start + Duration::from_secs(599)));
        assert!(budget.is_exhausted(start + Duration::from_secs(600)));
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(3600)), start).describe(),
            "1 hour limit"
        );
    }

    #[test]
    fn schedule_commands_split_into_list_cancel_and_add() {
        assert_eq!(parse_schedule_command(""), ScheduleCommand::List);
        assert_eq!(parse_schedule_command(" LIST "), ScheduleCommand::List);
        assert_eq!(
            parse_schedule_command("cancel 3"),
            ScheduleCommand::Cancel("3".into())
        );
        assert_eq!(
            parse_schedule_command("2h30m check the build\nand report"),
            ScheduleCommand::Add {
                when: "2h30m".into(),
                text: "check the build\nand report".into()
            }
        );
    }

    #[test]
    fn schedule_times_read_as_durations_clocks_or_the_reset() {
        let now = Local.with_ymd_and_hms(2026, 3, 10, 13, 0, 0).unwrap();
        let utc_now = now.with_timezone(&Utc);
        assert_eq!(
            resolve_schedule_time("2h30m", now, None),
            Ok(utc_now + chrono::Duration::minutes(150))
        );
        assert_eq!(
            resolve_schedule_time("1d", now, None),
            Ok(utc_now + chrono::Duration::days(1))
        );
        assert_eq!(
            resolve_schedule_time("0m", now, None),
            Err("A duration must be longer than zero.".into())
        );
        let at = |day: u32, hour: u32, minute: u32| {
            Ok(Local
                .with_ymd_and_hms(2026, 3, day, hour, minute, 0)
                .unwrap()
                .with_timezone(&Utc))
        };
        assert_eq!(resolve_schedule_time("14:05", now, None), at(10, 14, 5));
        assert_eq!(resolve_schedule_time("2pm", now, None), at(10, 14, 0));
        assert_eq!(resolve_schedule_time("9am", now, None), at(11, 9, 0));
        assert_eq!(resolve_schedule_time("12:00", now, None), at(11, 12, 0));
        assert_eq!(
            resolve_schedule_time("13pm", now, None),
            Err("\"13pm\" is not a valid clock time.".into())
        );
        assert_eq!(
            resolve_schedule_time("25:00", now, None),
            Err("\"25:00\" is not a valid clock time.".into())
        );
        assert_eq!(
            resolve_schedule_time("5", now, None),
            Err(
                "Unknown time \"5\". Use a duration (2h30m), a clock time (14:05) or reset.".into()
            )
        );
        let reset = utc_now + chrono::Duration::hours(2);
        assert_eq!(
            resolve_schedule_time("reset", now, Some(reset)),
            Ok(reset + chrono::Duration::seconds(30))
        );
        assert!(
            resolve_schedule_time("limit", now, Some(utc_now))
                .unwrap_err()
                .starts_with("omp does not know when")
        );
    }

    #[test]
    fn countdowns_round_up_to_minutes_or_seconds() {
        assert_eq!(countdown(Duration::from_millis(1)), "1s");
        assert_eq!(countdown(Duration::from_secs(59)), "59s");
        assert_eq!(countdown(Duration::from_secs(60)), "1m");
        assert_eq!(countdown(Duration::from_secs(61)), "2m");
        assert_eq!(countdown(Duration::from_secs(9000)), "2h30m");
        assert_eq!(countdown(Duration::from_secs(7200)), "2h");
        assert_eq!(countdown(Duration::from_secs(93_600)), "1d2h");
    }

    #[test]
    fn the_schedule_lists_each_prompt_with_its_time() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        assert_eq!(
            format_schedule_list(&[], now),
            "No scheduled prompts. Schedule one with /schedule <2h30m|14:05|reset> <prompt>."
        );
        let prompts = [
            ScheduledPrompt {
                id: 1,
                text: "check\nthe build".into(),
                due: now + chrono::Duration::minutes(90),
            },
            ScheduledPrompt {
                id: 2,
                text: "now".into(),
                due: now,
            },
        ];
        let clock = (now + chrono::Duration::minutes(90))
            .with_timezone(&Local)
            .format("%H:%M")
            .to_string();
        assert_eq!(
            format_schedule_list(&prompts, now),
            format!(
                "#1  {clock} (in 1h30m)  check the build\n#2  sending  now\n\nCancel one with /schedule cancel <id>, or all with /schedule cancel all."
            )
        );
    }

    fn cond(until: bool, command: &str) -> LoopCondition {
        LoopCondition {
            command: command.to_string(),
            until,
        }
    }

    fn exited(code: Option<i32>, output: &str) -> Result<ConditionExit> {
        Ok(ConditionExit::Exited {
            code,
            output: output.to_string(),
        })
    }

    fn local_now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 3, 10, 13, 0, 0).unwrap()
    }

    fn local_at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Local
            .with_ymd_and_hms(2026, 3, day, hour, minute, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn scheduled(id: u64, text: &str, due: DateTime<Utc>) -> ScheduledPrompt {
        ScheduledPrompt {
            id,
            text: text.to_string(),
            due,
        }
    }

    macro_rules! unit_case {
        ($name:ident, $unit:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(time_unit($unit), $expected, "{:?}", $unit);
            }
        };
    }

    unit_case!(unit_seconds_letter, "s", Some(1));
    unit_case!(unit_seconds_abbreviation, "sec", Some(1));
    unit_case!(unit_seconds_plural_abbreviation, "secs", Some(1));
    unit_case!(unit_second_singular, "second", Some(1));
    unit_case!(unit_seconds_plural, "seconds", Some(1));
    unit_case!(unit_minutes_letter, "m", Some(60));
    unit_case!(unit_minutes_abbreviation, "min", Some(60));
    unit_case!(unit_minutes_plural_abbreviation, "mins", Some(60));
    unit_case!(unit_minute_singular, "minute", Some(60));
    unit_case!(unit_minutes_plural, "minutes", Some(60));
    unit_case!(unit_hours_letter, "h", Some(3600));
    unit_case!(unit_hours_abbreviation, "hr", Some(3600));
    unit_case!(unit_hours_plural_abbreviation, "hrs", Some(3600));
    unit_case!(unit_hour_singular, "hour", Some(3600));
    unit_case!(unit_hours_plural, "hours", Some(3600));
    unit_case!(unit_days_unsupported, "d", None);
    unit_case!(unit_milliseconds_unsupported, "ms", None);
    unit_case!(unit_empty_unsupported, "", None);
    unit_case!(unit_uppercase_unsupported, "S", None);
    unit_case!(unit_word_days_unsupported, "days", None);
    unit_case!(unit_word_weeks_unsupported, "weeks", None);

    macro_rules! first_word_case {
        ($name:ident, $input:expr, $first:expr, $rest:expr) => {
            #[test]
            fn $name() {
                assert_eq!(split_first_word($input), ($first, $rest));
            }
        };
    }

    first_word_case!(first_word_empty_input, "", "", "");
    first_word_case!(first_word_without_spaces, "word", "word", "");
    first_word_case!(first_word_leading_space, "  word rest", "", "word rest");
    first_word_case!(first_word_splits_once, "one two three", "one", "two three");
    first_word_case!(
        first_word_collapses_leading_gap,
        "one   two  three ",
        "one",
        "two  three"
    );
    first_word_case!(first_word_tab_separated, "one\ttwo", "one", "two");
    first_word_case!(first_word_newline_separated, "one\ntwo", "one", "two");
    first_word_case!(first_word_unicode_words, "привет мир", "привет", "мир");
    first_word_case!(first_word_trailing_space_only, "word ", "word", "");
    first_word_case!(first_word_leading_tab, "\tword rest", "", "word rest");

    macro_rules! positive_case {
        ($name:ident, $digits:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(positive($digits), $expected);
            }
        };
    }

    positive_case!(positive_rejects_zero, "0", None);
    positive_case!(positive_accepts_one, "1", Some(1));
    positive_case!(positive_accepts_leading_zero, "007", Some(7));
    positive_case!(positive_rejects_only_zeros, "000", None);
    positive_case!(positive_rejects_negative, "-1", None);
    positive_case!(positive_rejects_decimal, "1.0", None);
    positive_case!(positive_rejects_whitespace, " 1", None);
    positive_case!(positive_rejects_suffix_space, "1 ", None);
    positive_case!(positive_rejects_empty, "", None);
    positive_case!(positive_rejects_word, "one", None);
    positive_case!(
        positive_accepts_maximum,
        "18446744073709551615",
        Some(u64::MAX)
    );
    positive_case!(positive_rejects_overflow, "18446744073709551616", None);

    macro_rules! compound_duration_case {
        ($name:ident, $token:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(compound_duration($token), $expected);
            }
        };
    }

    compound_duration_case!(
        compound_seconds_short,
        "1s",
        Some(Ok(Duration::from_secs(1)))
    );
    compound_duration_case!(
        compound_seconds_sec,
        "2sec",
        Some(Ok(Duration::from_secs(2)))
    );
    compound_duration_case!(
        compound_seconds_secs,
        "3secs",
        Some(Ok(Duration::from_secs(3)))
    );
    compound_duration_case!(
        compound_seconds_word,
        "4second",
        Some(Ok(Duration::from_secs(4)))
    );
    compound_duration_case!(
        compound_seconds_plural,
        "5seconds",
        Some(Ok(Duration::from_secs(5)))
    );
    compound_duration_case!(
        compound_minutes_short,
        "2m",
        Some(Ok(Duration::from_secs(120)))
    );
    compound_duration_case!(
        compound_minutes_min,
        "2min",
        Some(Ok(Duration::from_secs(120)))
    );
    compound_duration_case!(
        compound_minutes_mins,
        "2mins",
        Some(Ok(Duration::from_secs(120)))
    );
    compound_duration_case!(
        compound_minutes_word,
        "2minute",
        Some(Ok(Duration::from_secs(120)))
    );
    compound_duration_case!(
        compound_minutes_plural,
        "2minutes",
        Some(Ok(Duration::from_secs(120)))
    );
    compound_duration_case!(
        compound_hours_short,
        "3h",
        Some(Ok(Duration::from_secs(10800)))
    );
    compound_duration_case!(
        compound_hours_hr,
        "3hr",
        Some(Ok(Duration::from_secs(10800)))
    );
    compound_duration_case!(
        compound_hours_hrs,
        "3hrs",
        Some(Ok(Duration::from_secs(10800)))
    );
    compound_duration_case!(
        compound_hours_word,
        "3hour",
        Some(Ok(Duration::from_secs(10800)))
    );
    compound_duration_case!(
        compound_hours_plural,
        "3hours",
        Some(Ok(Duration::from_secs(10800)))
    );
    compound_duration_case!(
        compound_hours_and_minutes,
        "1h30m",
        Some(Ok(Duration::from_secs(5400)))
    );
    compound_duration_case!(
        compound_all_units,
        "1h30m15s",
        Some(Ok(Duration::from_secs(5415)))
    );
    compound_duration_case!(
        compound_minutes_and_seconds,
        "2m3s",
        Some(Ok(Duration::from_secs(123)))
    );
    compound_duration_case!(compound_empty_is_zero, "", Some(Ok(Duration::ZERO)));
    compound_duration_case!(
        compound_unknown_unit,
        "10w",
        Some(Err(
            "Loop duration unit must be seconds, minutes, or hours.".to_string()
        ))
    );
    compound_duration_case!(
        compound_zero_segment,
        "0s",
        Some(Err("Loop duration must be positive.".to_string()))
    );
    compound_duration_case!(
        compound_zero_later_segment,
        "1m0s",
        Some(Err("Loop duration must be positive.".to_string()))
    );
    compound_duration_case!(compound_digits_without_unit, "0", None);
    compound_duration_case!(compound_unit_without_digits, "m", None);
    compound_duration_case!(compound_decimal_unsupported, "1.5h", None);
    compound_duration_case!(compound_uppercase_unsupported, "1H", None);
    compound_duration_case!(compound_whitespace_unsupported, "1m 2s", None);
    compound_duration_case!(
        compound_milliseconds_unit,
        "1ms",
        Some(Err(
            "Loop duration unit must be seconds, minutes, or hours.".to_string()
        ))
    );
    compound_duration_case!(
        compound_day_unit,
        "1h1d",
        Some(Err(
            "Loop duration unit must be seconds, minutes, or hours.".to_string()
        ))
    );
    compound_duration_case!(
        compound_maximum_seconds,
        "18446744073709551615s",
        Some(Ok(Duration::from_secs(u64::MAX)))
    );
    compound_duration_case!(
        compound_overflowing_seconds,
        "18446744073709551616s",
        Some(Err("Loop duration must be positive.".to_string()))
    );

    macro_rules! loop_case {
        ($name:ident, $input:expr, $limit:expr, $condition:expr, $prompt:expr) => {
            #[test]
            fn $name() {
                assert_eq!(
                    parse_loop_arguments($input),
                    Ok(LoopArguments {
                        limit: $limit,
                        condition: $condition,
                        prompt: $prompt,
                    }),
                    "{:?}",
                    $input
                );
            }
        };
    }

    macro_rules! loop_error {
        ($name:ident, $input:expr, $error:expr) => {
            #[test]
            fn $name() {
                assert_eq!(
                    parse_loop_arguments($input),
                    Err($error.to_string()),
                    "{:?}",
                    $input
                );
            }
        };
    }

    loop_case!(loop_arguments_empty, "", None, None, None);
    loop_case!(loop_arguments_whitespace, "   \t ", None, None, None);
    loop_case!(
        loop_arguments_single_count,
        "1",
        Some(LoopLimit::Iterations(1)),
        None,
        None
    );
    loop_case!(
        loop_arguments_padded_count,
        "007",
        Some(LoopLimit::Iterations(7)),
        None,
        None
    );
    loop_case!(
        loop_arguments_count_with_prompt,
        "10 go now",
        Some(LoopLimit::Iterations(10)),
        None,
        Some("go now".to_string())
    );
    loop_case!(
        loop_arguments_count_with_numeric_prompt,
        "10 5",
        Some(LoopLimit::Iterations(10)),
        None,
        Some("5".to_string())
    );
    loop_case!(
        loop_arguments_trimmed_prompt,
        " 3  do it ",
        Some(LoopLimit::Iterations(3)),
        None,
        Some("do it".to_string())
    );
    loop_case!(
        loop_arguments_minutes,
        "10m",
        Some(LoopLimit::Duration(Duration::from_secs(600))),
        None,
        None
    );
    loop_case!(
        loop_arguments_uppercase_minutes,
        "10M",
        Some(LoopLimit::Duration(Duration::from_secs(600))),
        None,
        None
    );
    loop_case!(
        loop_arguments_spaced_unit,
        "10 m",
        Some(LoopLimit::Duration(Duration::from_secs(600))),
        None,
        None
    );
    loop_case!(
        loop_arguments_word_unit,
        "10 minutes",
        Some(LoopLimit::Duration(Duration::from_secs(600))),
        None,
        None
    );
    loop_case!(
        loop_arguments_word_unit_prompt,
        "10 minutes go now",
        Some(LoopLimit::Duration(Duration::from_secs(600))),
        None,
        Some("go now".to_string())
    );
    loop_case!(
        loop_arguments_hours_and_minutes,
        "1h30m",
        Some(LoopLimit::Duration(Duration::from_secs(5400))),
        None,
        None
    );
    loop_case!(
        loop_arguments_uppercase_compound,
        "1H30M",
        Some(LoopLimit::Duration(Duration::from_secs(5400))),
        None,
        None
    );
    loop_case!(
        loop_arguments_seconds_with_prompt,
        "30s do",
        Some(LoopLimit::Duration(Duration::from_secs(30))),
        None,
        Some("do".to_string())
    );
    loop_case!(
        loop_arguments_prompt_only,
        "hello world",
        None,
        None,
        Some("hello world".to_string())
    );
    loop_case!(
        loop_arguments_while_flag,
        "--while true",
        None,
        Some(cond(false, "true")),
        None
    );
    loop_case!(
        loop_arguments_until_quoted,
        "--until 'bun test'",
        None,
        Some(cond(true, "bun test")),
        None
    );
    loop_case!(
        loop_arguments_while_equals,
        "--while=\"make check\" go",
        None,
        Some(cond(false, "make check")),
        Some("go".to_string())
    );
    loop_case!(
        loop_arguments_until_equals_quoted,
        "--until='a b' go now",
        None,
        Some(cond(true, "a b")),
        Some("go now".to_string())
    );
    loop_case!(
        loop_arguments_count_and_while,
        "2 --while true go",
        Some(LoopLimit::Iterations(2)),
        Some(cond(false, "true")),
        Some("go".to_string())
    );
    loop_case!(
        loop_arguments_duration_and_until,
        "1m --until 'sleep 1'",
        Some(LoopLimit::Duration(Duration::from_secs(60))),
        Some(cond(true, "sleep 1")),
        None
    );
    loop_case!(
        loop_arguments_condition_multiline_command,
        "--while 'echo\nhi' go",
        None,
        Some(cond(false, "echo\nhi")),
        Some("go".to_string())
    );
    loop_case!(
        loop_arguments_condition_with_spaces,
        "5 --while \"test -f a b\" fix",
        Some(LoopLimit::Iterations(5)),
        Some(cond(false, "test -f a b")),
        Some("fix".to_string())
    );
    loop_case!(
        loop_arguments_prompt_mentions_flag_later,
        "fix --while true",
        None,
        None,
        Some("fix --while true".to_string())
    );
    loop_case!(
        loop_arguments_while_after_prompt_word,
        "--while echo rest",
        None,
        Some(cond(false, "echo")),
        Some("rest".to_string())
    );
    loop_case!(
        loop_arguments_until_value_quoted_tail,
        "--until 'ok'   done  now",
        None,
        Some(cond(true, "ok")),
        Some("done  now".to_string())
    );
    loop_case!(
        loop_arguments_flag_equals_unquoted_multiple,
        "--while=echo rest words",
        None,
        Some(cond(false, "echo")),
        Some("rest words".to_string())
    );

    loop_error!(loop_arguments_signed_count_is_usage, "+5", LOOP_USAGE);
    loop_error!(loop_arguments_negative_count_is_usage, "-3", LOOP_USAGE);
    loop_error!(loop_arguments_decimal_duration_is_usage, "1.5", LOOP_USAGE);
    loop_error!(loop_arguments_exponent_is_usage, "1e3", LOOP_USAGE);
    loop_error!(
        loop_arguments_zero_count,
        "0",
        "Loop count must be a positive integer."
    );
    loop_error!(
        loop_arguments_zero_duration,
        "0m",
        "Loop duration must be positive."
    );
    loop_error!(
        loop_arguments_zero_compound_duration,
        "0s",
        "Loop duration must be positive."
    );
    loop_error!(
        loop_arguments_zero_unit_duration,
        "0 seconds",
        "Loop duration must be positive."
    );
    loop_error!(
        loop_arguments_unknown_unit,
        "10w",
        "Loop duration unit must be seconds, minutes, or hours."
    );
    loop_error!(
        loop_arguments_milliseconds_unit,
        "10ms",
        "Loop duration unit must be seconds, minutes, or hours."
    );
    loop_error!(
        loop_arguments_missing_condition_command,
        "--until",
        "--until needs a shell command. Quote it when it contains spaces: /loop --until 'bun test'."
    );
    loop_error!(
        loop_arguments_missing_while_command,
        "--while",
        "--while needs a shell command. Quote it when it contains spaces: /loop --while 'bun test'."
    );
    loop_error!(
        loop_arguments_empty_equals_command,
        "--while=",
        "--while needs a shell command. Quote it when it contains spaces: /loop --while 'bun test'."
    );
    loop_error!(
        loop_arguments_empty_quoted_command,
        "--while ''",
        "--while needs a shell command. Quote it when it contains spaces: /loop --while 'bun test'."
    );
    loop_error!(
        loop_arguments_dash_command,
        "--while -",
        "--while needs a shell command. Quote it when it contains spaces: /loop --while 'bun test'."
    );
    loop_error!(
        loop_arguments_flaglike_command,
        "--while --x",
        "--while needs a shell command. Quote it when it contains spaces: /loop --while 'bun test'."
    );
    loop_error!(
        loop_arguments_unterminated_single_quote,
        "--while 'oops",
        "--while has an unterminated quote."
    );
    loop_error!(
        loop_arguments_unterminated_double_quote,
        "--until \"oops",
        "--until has an unterminated quote."
    );
    loop_error!(
        loop_arguments_two_conditions,
        "--while true --until false",
        "Use only one of --while or --until."
    );
    loop_error!(
        loop_arguments_repeated_condition,
        "--while true --while false",
        "Use only one of --while or --until."
    );
    loop_error!(
        loop_arguments_unknown_long_flag,
        "--forever go",
        format!("Unknown /loop flag --forever. {LOOP_USAGE}")
    );
    loop_error!(
        loop_arguments_unknown_bare_flag,
        "--",
        format!("Unknown /loop flag --. {LOOP_USAGE}")
    );
    loop_error!(
        loop_arguments_unknown_equals_flag,
        "--bad=x go",
        format!("Unknown /loop flag --bad. {LOOP_USAGE}")
    );
    loop_error!(
        loop_arguments_unknown_attached_flag,
        "--badX go",
        format!("Unknown /loop flag --badX. {LOOP_USAGE}")
    );
    loop_error!(
        loop_arguments_condition_before_unknown_flag,
        "--while true --bad",
        format!("Unknown /loop flag --bad. {LOOP_USAGE}")
    );

    macro_rules! shell_word_case {
        ($name:ident, $input:expr, $value:expr, $rest:expr) => {
            #[test]
            fn $name() {
                assert_eq!(
                    read_shell_word($input),
                    Some(Ok(($value.to_string(), $rest.to_string()))),
                    "{:?}",
                    $input
                );
            }
        };
    }

    macro_rules! shell_word_error {
        ($name:ident, $input:expr) => {
            #[test]
            fn $name() {
                assert_eq!(read_shell_word($input), Some(Err(())), "{:?}", $input);
            }
        };
    }

    macro_rules! shell_word_none {
        ($name:ident, $input:expr) => {
            #[test]
            fn $name() {
                assert_eq!(read_shell_word($input), None, "{:?}", $input);
            }
        };
    }

    shell_word_case!(shell_word_plain, "abc rest", "abc", "rest");
    shell_word_case!(shell_word_trailing_spaces, "abc   ", "abc", "");
    shell_word_case!(shell_word_leading_spaces, "   abc", "abc", "");
    shell_word_case!(shell_word_tab_separator, "a\tb", "a", "b");
    shell_word_case!(shell_word_newline_separator, "a\nb", "a", "b");
    shell_word_case!(shell_word_crlf_separator, "a\r\nb", "a", "b");
    shell_word_case!(shell_word_single_quotes_join, "a'b c'd", "ab cd", "");
    shell_word_case!(shell_word_double_quotes_join, "a\"b c\"d", "ab cd", "");
    shell_word_case!(shell_word_empty_single_quotes, "'' rest", "", "rest");
    shell_word_case!(shell_word_empty_double_quotes, "\"\" x", "", "x");
    shell_word_case!(shell_word_adjacent_quotes, "a''b", "ab", "");
    shell_word_case!(shell_word_escaped_space, r"a\ b", "a b", "");
    shell_word_case!(shell_word_escaped_space_rest, r"a\ b c", "a b", "c");
    shell_word_case!(shell_word_trailing_backslash, r#"a\"#, "a\\", "");
    shell_word_case!(
        shell_word_escaped_double_quote,
        r#""say \"hi\"""#,
        "say \"hi\"",
        ""
    );
    shell_word_case!(shell_word_escaped_backslash, r#""a\\b" x"#, "a\\b", "x");
    shell_word_case!(shell_word_escaped_dollar, r#""\$HOME" x"#, "$HOME", "x");
    shell_word_case!(shell_word_escaped_backtick, r#""\`x\`" y"#, "`x`", "y");
    shell_word_case!(shell_word_unknown_double_escape, r#""\n" x"#, "\\n", "x");
    shell_word_case!(shell_word_single_keeps_backslash, "a'\\n'b", "a\\nb", "");
    shell_word_case!(shell_word_apostrophe_inside_double, r#""it's""#, "it's", "");
    shell_word_case!(shell_word_double_quote_inside_single, "'a\"b'", "a\"b", "");
    shell_word_case!(shell_word_unicode_words, "привет мир", "привет", "мир");
    shell_word_case!(shell_word_quoted_unicode, "'«a b»' x", "«a b»", "x");
    shell_word_case!(shell_word_double_quoted_unicode, "\"дом 🏠\"", "дом 🏠", "");
    shell_word_case!(shell_word_rest_starts_quote, "'a'   'b'", "a", "'b'");
    shell_word_case!(shell_word_keeps_inner_spaces, "a'  b  ' c", "a  b  ", "c");
    shell_word_case!(shell_word_quoted_spaces_only, "\"  \"", "  ", "");
    shell_word_case!(
        shell_word_rest_keeps_quoted_spaces,
        "a \"b c\"  d",
        "a",
        "\"b c\"  d"
    );
    shell_word_case!(shell_word_double_inside_single, "'a\"b'", "a\"b", "");
    shell_word_error!(shell_word_unterminated_single, "'abc");
    shell_word_error!(shell_word_unterminated_double, "\"abc");
    shell_word_error!(shell_word_unterminated_after_content, "a'b");
    shell_word_error!(shell_word_unterminated_escaped_quote, r#""abc\""#);
    shell_word_none!(shell_word_empty, "");
    shell_word_none!(shell_word_spaces, "   ");
    shell_word_none!(shell_word_whitespace_mix, "\t\n\r ");
    shell_word_none!(shell_word_only_tabs, "\t\t");

    macro_rules! verdict_case {
        ($name:ident, $condition:expr, $exit:expr, $expected:expr) => {
            #[test]
            fn $name() {
                let condition = $condition;
                let exit: Result<ConditionExit> = $exit;
                assert_eq!(condition_verdict(&condition, &exit), $expected);
            }
        };
    }

    verdict_case!(
        verdict_until_continues_while_failing,
        cond(true, "bun test"),
        exited(Some(1), ""),
        Ok(())
    );
    verdict_case!(
        verdict_until_stops_when_satisfied,
        cond(true, "bun test"),
        exited(Some(0), ""),
        Err("Loop condition `bun test` is now satisfied. Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_until_other_failure,
        cond(true, "bun test"),
        exited(Some(2), ""),
        Err("Loop condition `bun test` failed (exit 2). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_until_signal_exit,
        cond(true, "bun test"),
        exited(None, ""),
        Err("Loop condition `bun test` failed (no exit status). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_while_continues_on_success,
        cond(false, "bun test"),
        exited(Some(0), ""),
        Ok(())
    );
    verdict_case!(
        verdict_while_stops_on_one,
        cond(false, "bun test"),
        exited(Some(1), ""),
        Err("Loop condition `bun test` no longer holds. Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_while_other_failure,
        cond(false, "bun test"),
        exited(Some(127), ""),
        Err("Loop condition `bun test` failed (exit 127). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_while_negative_exit,
        cond(false, "bun test"),
        exited(Some(-1), ""),
        Err("Loop condition `bun test` failed (exit -1). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_while_signal_exit,
        cond(false, "bun test"),
        exited(None, ""),
        Err("Loop condition `bun test` failed (no exit status). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_until_timed_out,
        cond(true, "bun test"),
        Ok(ConditionExit::TimedOut),
        Err("Loop condition `bun test` timed out after 30s. Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_while_timed_out,
        cond(false, "bun test"),
        Ok(ConditionExit::TimedOut),
        Err("Loop condition `bun test` timed out after 30s. Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_output_first_nonempty_line,
        cond(false, "bun test"),
        exited(Some(2), "\n  first line  \nsecond"),
        Err(
            "Loop condition `bun test` failed (exit 2): first line. Loop mode disabled."
                .to_string()
        )
    );
    verdict_case!(
        verdict_output_ignores_blank_lines,
        cond(false, "bun test"),
        exited(Some(3), "   \n\n  only  "),
        Err("Loop condition `bun test` failed (exit 3): only. Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_output_whitespace_only_has_no_detail,
        cond(false, "bun test"),
        exited(Some(3), " \n\t"),
        Err("Loop condition `bun test` failed (exit 3). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_runner_error,
        cond(false, "bun test"),
        Err(anyhow::anyhow!("boom")),
        Err("Loop condition `bun test` could not run: boom. Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_runner_error_collapses_lines,
        cond(true, "bun test"),
        Err(anyhow::anyhow!("first\n  second  \nthird")),
        Err(
            "Loop condition `bun test` could not run: first second third. Loop mode disabled."
                .to_string()
        )
    );
    verdict_case!(
        verdict_command_preview_wraps,
        cond(false, "  cargo   test  --all  "),
        exited(Some(2), ""),
        Err("Loop condition `cargo test --all` failed (exit 2). Loop mode disabled.".to_string())
    );
    verdict_case!(
        verdict_until_does_not_require_empty_output,
        cond(true, "bun test"),
        exited(Some(1), "noisy output\nmore"),
        Ok(())
    );

    #[test]
    fn verdict_truncates_long_failure_output() {
        let condition = cond(false, "bun test");
        let output = format!("{} extra", "x".repeat(100));
        let error = condition_verdict(&condition, &exited(Some(2), &output)).unwrap_err();
        assert_eq!(
            error,
            format!(
                "Loop condition `bun test` failed (exit 2): {}…. Loop mode disabled.",
                "x".repeat(79)
            )
        );
    }

    #[test]
    fn verdict_truncates_long_runner_error() {
        let condition = cond(false, "bun test");
        let exit: Result<ConditionExit> = Err(anyhow::anyhow!("{} tail", "e".repeat(100)));
        let error = condition_verdict(&condition, &exit).unwrap_err();
        assert_eq!(
            error,
            format!(
                "Loop condition `bun test` could not run: {}…. Loop mode disabled.",
                "e".repeat(79)
            )
        );
    }

    #[test]
    fn budgets_start_full_and_consume_iterations() {
        let now = Instant::now();
        let mut budget = LoopBudget::new(LoopLimit::Iterations(3), now);
        assert_eq!(budget.describe(), "3 of 3 iterations remaining");
        assert!(!budget.is_exhausted(now));
        assert!(budget.consume(now));
        assert_eq!(budget.describe(), "2 of 3 iterations remaining");
        assert!(budget.consume(now));
        assert!(budget.consume(now));
        assert_eq!(budget.describe(), "0 of 3 iterations remaining");
        assert!(budget.is_exhausted(now));
        assert!(!budget.consume(now));
    }

    #[test]
    fn budgets_describe_single_iteration() {
        let now = Instant::now();
        let budget = LoopBudget::new(LoopLimit::Iterations(1), now);
        assert_eq!(budget.describe(), "1 of 1 iteration remaining");
    }

    #[test]
    fn duration_budgets_expire_at_deadline() {
        let now = Instant::now();
        let mut budget = LoopBudget::new(LoopLimit::Duration(Duration::from_secs(10)), now);
        assert!(!budget.is_exhausted(now));
        assert!(budget.consume(now + Duration::from_secs(9)));
        assert!(!budget.consume(now + Duration::from_secs(10)));
        assert!(budget.is_exhausted(now + Duration::from_secs(10)));
        assert!(budget.is_exhausted(now + Duration::from_secs(11)));
    }

    #[test]
    fn duration_budget_describes_seconds() {
        let now = Instant::now();
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(1)), now).describe(),
            "1 second limit"
        );
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(90)), now).describe(),
            "90 seconds limit"
        );
    }

    #[test]
    fn duration_budget_describes_minutes() {
        let now = Instant::now();
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(60)), now).describe(),
            "1 minute limit"
        );
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(120)), now).describe(),
            "2 minutes limit"
        );
    }

    #[test]
    fn duration_budget_describes_hours() {
        let now = Instant::now();
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(3600)), now).describe(),
            "1 hour limit"
        );
        assert_eq!(
            LoopBudget::new(LoopLimit::Duration(Duration::from_secs(7200)), now).describe(),
            "2 hours limit"
        );
    }

    macro_rules! schedule_command_case {
        ($name:ident, $input:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(parse_schedule_command($input), $expected, "{:?}", $input);
            }
        };
    }

    schedule_command_case!(schedule_command_empty_is_list, "", ScheduleCommand::List);
    schedule_command_case!(
        schedule_command_whitespace_is_list,
        "   ",
        ScheduleCommand::List
    );
    schedule_command_case!(schedule_command_list_word, "list", ScheduleCommand::List);
    schedule_command_case!(
        schedule_command_uppercase_list,
        "LIST",
        ScheduleCommand::List
    );
    schedule_command_case!(
        schedule_command_list_ignores_arguments,
        "list anything",
        ScheduleCommand::List
    );
    schedule_command_case!(
        schedule_command_cancel_id,
        "cancel 3",
        ScheduleCommand::Cancel("3".into())
    );
    schedule_command_case!(
        schedule_command_cancel_uppercase,
        "CANCEL all",
        ScheduleCommand::Cancel("all".into())
    );
    schedule_command_case!(
        schedule_command_cancel_empty_target,
        "cancel",
        ScheduleCommand::Cancel("".into())
    );
    schedule_command_case!(
        schedule_command_cancel_hash,
        "  cancel   #4  ",
        ScheduleCommand::Cancel("#4".into())
    );
    schedule_command_case!(
        schedule_command_add_duration,
        "2h30m check it",
        ScheduleCommand::Add {
            when: "2h30m".into(),
            text: "check it".into()
        }
    );
    schedule_command_case!(
        schedule_command_add_clock,
        "14:05 stand up",
        ScheduleCommand::Add {
            when: "14:05".into(),
            text: "stand up".into()
        }
    );
    schedule_command_case!(
        schedule_command_add_without_text,
        "reset",
        ScheduleCommand::Add {
            when: "reset".into(),
            text: "".into()
        }
    );
    schedule_command_case!(
        schedule_command_add_keeps_newlines,
        "  1h line one\nline two  ",
        ScheduleCommand::Add {
            when: "1h".into(),
            text: "line one\nline two".into()
        }
    );
    schedule_command_case!(
        schedule_command_cancel_requires_word,
        "cancelled 1",
        ScheduleCommand::Add {
            when: "cancelled".into(),
            text: "1".into()
        }
    );
    schedule_command_case!(
        schedule_command_list_prefixed_is_add,
        "listed 1",
        ScheduleCommand::Add {
            when: "listed".into(),
            text: "1".into()
        }
    );

    macro_rules! schedule_duration_case {
        ($name:ident, $token:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(schedule_duration($token), $expected, "{:?}", $token);
            }
        };
    }

    schedule_duration_case!(schedule_duration_seconds, "10s", Some(10));
    schedule_duration_case!(schedule_duration_minutes, "10m", Some(600));
    schedule_duration_case!(schedule_duration_hours, "1h", Some(3600));
    schedule_duration_case!(schedule_duration_days, "1d", Some(86400));
    schedule_duration_case!(schedule_duration_all_units, "1d2h3m4s", Some(93784));
    schedule_duration_case!(schedule_duration_two_days, "2d", Some(172800));
    schedule_duration_case!(schedule_duration_zero_seconds, "0s", Some(0));
    schedule_duration_case!(schedule_duration_zero_minutes, "0m", Some(0));
    schedule_duration_case!(schedule_duration_leading_zeros, "01h", Some(3600));
    schedule_duration_case!(schedule_duration_missing_unit, "1", None);
    schedule_duration_case!(schedule_duration_missing_digits, "s", None);
    schedule_duration_case!(schedule_duration_weeks_unsupported, "1w", None);
    schedule_duration_case!(schedule_duration_out_of_order, "1m1h", None);
    schedule_duration_case!(schedule_duration_repeated_unit, "1d1d", None);
    schedule_duration_case!(schedule_duration_uppercase_unit, "1H", None);
    schedule_duration_case!(schedule_duration_trailing_digits, "1h30", None);
    schedule_duration_case!(schedule_duration_milliseconds, "1ms", None);
    schedule_duration_case!(schedule_duration_decimal, "1.5h", None);
    schedule_duration_case!(schedule_duration_whitespace, " 1h", None);
    schedule_duration_case!(schedule_duration_trailing_space, "1h ", None);
    schedule_duration_case!(schedule_duration_empty, "", None);
    schedule_duration_case!(
        schedule_duration_maximum_seconds,
        "18446744073709551615s",
        Some(u64::MAX)
    );
    schedule_duration_case!(
        schedule_duration_overflowing_parse,
        "18446744073709551616s",
        None
    );
    schedule_duration_case!(
        schedule_duration_overflowing_add,
        "18446744073709551615s1s",
        None
    );
    schedule_duration_case!(
        schedule_duration_overflowing_multiply,
        "9999999999999999999d",
        None
    );

    macro_rules! schedule_clock_case {
        ($name:ident, $token:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(schedule_clock($token), $expected, "{:?}", $token);
            }
        };
    }

    schedule_clock_case!(
        schedule_clock_hour_minute,
        "14:05",
        Some((14, Some(5), None))
    );
    schedule_clock_case!(
        schedule_clock_single_digit_hour,
        "2pm",
        Some((2, None, Some("pm")))
    );
    schedule_clock_case!(
        schedule_clock_with_space,
        "2 pm",
        Some((2, None, Some("pm")))
    );
    schedule_clock_case!(schedule_clock_hour_only, "14", Some((14, None, None)));
    schedule_clock_case!(
        schedule_clock_midnight_am,
        "12am",
        Some((12, None, Some("am")))
    );
    schedule_clock_case!(schedule_clock_noon_pm, "12pm", Some((12, None, Some("pm"))));
    schedule_clock_case!(schedule_clock_zero_hour, "0", Some((0, None, None)));
    schedule_clock_case!(
        schedule_clock_zero_padded,
        "01:05",
        Some((1, Some(5), None))
    );
    schedule_clock_case!(
        schedule_clock_zero_minutes,
        "00:00",
        Some((0, Some(0), None))
    );
    schedule_clock_case!(
        schedule_clock_minute_with_meridiem,
        "1:00am",
        Some((1, Some(0), Some("am")))
    );
    schedule_clock_case!(
        schedule_clock_out_of_range_hour_still_parses,
        "24:00",
        Some((24, Some(0), None))
    );
    schedule_clock_case!(schedule_clock_three_digits_rejected, "123", None);
    schedule_clock_case!(schedule_clock_empty_rejected, "", None);
    schedule_clock_case!(schedule_clock_single_minute_digit_rejected, "14:5", None);
    schedule_clock_case!(schedule_clock_seconds_rejected, "14:05:06", None);
    schedule_clock_case!(schedule_clock_bad_minutes_rejected, "14:xx", None);
    schedule_clock_case!(schedule_clock_missing_minutes_rejected, "14:", None);
    schedule_clock_case!(schedule_clock_uppercase_meridiem_rejected, "2PM", None);
    schedule_clock_case!(schedule_clock_trailing_space_rejected, "2 pm ", None);
    schedule_clock_case!(schedule_clock_leading_space_rejected, " 2pm", None);
    schedule_clock_case!(schedule_clock_junk_meridiem_rejected, "2pmx", None);
    schedule_clock_case!(schedule_clock_bad_minute_pair, "2:5pm", None);
    schedule_clock_case!(schedule_clock_four_digit_hour_rejected, "128:00", None);
    schedule_clock_case!(schedule_clock_trailing_minute_digit, "1:000", None);

    macro_rules! resolve_ok_case {
        ($name:ident, $when:expr, $day:expr, $hour:expr, $minute:expr) => {
            #[test]
            fn $name() {
                let now = local_now();
                assert_eq!(
                    resolve_schedule_time($when, now, None),
                    Ok(local_at($day, $hour, $minute)),
                    "{:?}",
                    $when
                );
            }
        };
    }

    macro_rules! resolve_duration_case {
        ($name:ident, $when:expr, $seconds:expr) => {
            #[test]
            fn $name() {
                let now = local_now();
                assert_eq!(
                    resolve_schedule_time($when, now, None),
                    Ok(now.with_timezone(&Utc) + chrono::Duration::seconds($seconds)),
                    "{:?}",
                    $when
                );
            }
        };
    }

    macro_rules! resolve_err_case {
        ($name:ident, $when:expr, $expected:expr) => {
            #[test]
            fn $name() {
                let now = local_now();
                assert_eq!(
                    resolve_schedule_time($when, now, None),
                    Err($expected.to_string()),
                    "{:?}",
                    $when
                );
            }
        };
    }

    resolve_ok_case!(resolve_afternoon_clock, "14:05", 10, 14, 5);
    resolve_ok_case!(resolve_pm_clock, "2pm", 10, 14, 0);
    resolve_ok_case!(resolve_next_morning, "9am", 11, 9, 0);
    resolve_ok_case!(resolve_passed_clock_moves_tomorrow, "12:00", 11, 12, 0);
    resolve_ok_case!(resolve_midnight_moves_tomorrow, "00:00", 11, 0, 0);
    resolve_ok_case!(resolve_passed_late_morning, "11:59", 11, 11, 59);
    resolve_ok_case!(resolve_same_clock_moves_tomorrow, "13:00", 11, 13, 0);
    resolve_ok_case!(resolve_one_minute_ahead, "13:01", 10, 13, 1);
    resolve_ok_case!(resolve_twelve_am, "12am", 11, 0, 0);
    resolve_ok_case!(resolve_twelve_thirty_am, "12:30am", 11, 0, 30);
    resolve_ok_case!(resolve_twelve_pm, "12pm", 11, 12, 0);
    resolve_ok_case!(resolve_afternoon_with_minutes, "2:30pm", 10, 14, 30);
    resolve_ok_case!(resolve_trimmed_uppercase_pm, " 2PM ", 10, 14, 0);
    resolve_ok_case!(resolve_early_morning_moves_tomorrow, "01:05", 11, 1, 5);
    resolve_ok_case!(resolve_midnight_without_colon, "0:00", 11, 0, 0);
    resolve_ok_case!(resolve_late_evening, "23:59", 10, 23, 59);
    resolve_ok_case!(resolve_noon_with_meridiem, "12:00pm", 11, 12, 0);
    resolve_ok_case!(resolve_midnight_with_meridiem, "12:00am", 11, 0, 0);
    resolve_ok_case!(
        resolve_one_pm_same_minute_moves_tomorrow,
        "1:00pm",
        11,
        13,
        0
    );
    resolve_ok_case!(resolve_pm_with_space, "2 pm", 10, 14, 0);

    resolve_duration_case!(resolve_seconds_duration, "30s", 30);
    resolve_duration_case!(resolve_minutes_duration, "5m", 300);
    resolve_duration_case!(resolve_hours_duration, "1h", 3600);
    resolve_duration_case!(resolve_days_duration, "1d", 86400);
    resolve_duration_case!(resolve_compound_duration, "1d2h3m4s", 93784);
    resolve_duration_case!(resolve_zero_hours_minutes, "0h1m", 60);
    resolve_duration_case!(resolve_trimmed_duration, " 2h ", 7200);
    resolve_duration_case!(resolve_uppercase_duration, "2H", 7200);
    resolve_duration_case!(resolve_zero_minutes_seconds, "1m0s", 60);

    resolve_err_case!(
        resolve_zero_seconds,
        "0s",
        "A duration must be longer than zero."
    );
    resolve_err_case!(
        resolve_zero_minutes,
        "0m",
        "A duration must be longer than zero."
    );
    resolve_err_case!(
        resolve_zero_days,
        "0d",
        "A duration must be longer than zero."
    );
    resolve_err_case!(
        resolve_weeks_unknown,
        "1w",
        "Unknown time \"1w\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_negative_unknown,
        "-1m",
        "Unknown time \"-1m\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_bare_number_unknown,
        "5",
        "Unknown time \"5\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_empty_unknown,
        "",
        "Unknown time \"\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_single_minute_digit_unknown,
        "14:5",
        "Unknown time \"14:5\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_extra_words_unknown,
        "2pm extra",
        "Unknown time \"2pm extra\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_clock_hour_only_without_minutes,
        "14",
        "Unknown time \"14\". Use a duration (2h30m), a clock time (14:05) or reset."
    );
    resolve_err_case!(
        resolve_invalid_hour,
        "24:00",
        "\"24:00\" is not a valid clock time."
    );
    resolve_err_case!(
        resolve_invalid_minute,
        "23:60",
        "\"23:60\" is not a valid clock time."
    );
    resolve_err_case!(
        resolve_invalid_midnight_pm,
        "0pm",
        "\"0pm\" is not a valid clock time."
    );
    resolve_err_case!(
        resolve_invalid_thirteen_pm,
        "13pm",
        "\"13pm\" is not a valid clock time."
    );
    resolve_err_case!(
        resolve_invalid_evening_am,
        "13am",
        "\"13am\" is not a valid clock time."
    );
    resolve_err_case!(
        resolve_invalid_meridiem_hour_in_compound,
        "12:75pm",
        "\"12:75pm\" is not a valid clock time."
    );

    #[test]
    fn reset_schedule_time_waits_for_the_limit_to_lift() {
        let now = local_now();
        let utc_now = now.with_timezone(&Utc);
        let reset = utc_now + chrono::Duration::hours(2);
        assert_eq!(
            resolve_schedule_time("reset", now, Some(reset)),
            Ok(reset + chrono::Duration::seconds(30))
        );
        assert_eq!(
            resolve_schedule_time("Limit", now, Some(reset)),
            Ok(reset + chrono::Duration::seconds(30))
        );
        assert_eq!(
            resolve_schedule_time(" RESET ", now, Some(reset)),
            Ok(reset + chrono::Duration::seconds(30))
        );
    }

    #[test]
    fn reset_schedule_time_requires_a_future_reset() {
        let now = local_now();
        let utc_now = now.with_timezone(&Utc);
        let expected: Result<DateTime<Utc>, String> = Err(
            "omp does not know when the current provider's rate limit resets. Use a duration (2h30m) or a clock time (14:05)."
                .to_string(),
        );
        assert_eq!(resolve_schedule_time("reset", now, None), expected);
        assert_eq!(resolve_schedule_time("reset", now, Some(utc_now)), expected);
        assert_eq!(
            resolve_schedule_time("reset", now, Some(utc_now - chrono::Duration::seconds(1))),
            expected
        );
    }

    #[test]
    fn countdown_seconds_round_up() {
        assert_eq!(countdown(Duration::ZERO), "0s");
        assert_eq!(countdown(Duration::from_millis(1)), "1s");
        assert_eq!(countdown(Duration::from_millis(999)), "1s");
        assert_eq!(countdown(Duration::from_millis(1000)), "1s");
        assert_eq!(countdown(Duration::from_millis(1001)), "2s");
        assert_eq!(countdown(Duration::from_millis(1500)), "2s");
        assert_eq!(countdown(Duration::from_millis(59_999)), "60s");
        assert_eq!(countdown(Duration::from_secs(59)), "59s");
    }

    #[test]
    fn countdown_minutes_round_up() {
        assert_eq!(countdown(Duration::from_secs(60)), "1m");
        assert_eq!(countdown(Duration::from_millis(60_001)), "2m");
        assert_eq!(countdown(Duration::from_secs(120)), "2m");
        assert_eq!(countdown(Duration::from_secs(121)), "3m");
    }

    #[test]
    fn countdown_hours_and_minutes() {
        assert_eq!(countdown(Duration::from_secs(3600)), "1h");
        assert_eq!(countdown(Duration::from_secs(3601)), "1h1m");
        assert_eq!(countdown(Duration::from_secs(5400)), "1h30m");
        assert_eq!(countdown(Duration::from_secs(7200)), "2h");
        assert_eq!(countdown(Duration::from_millis(3_599_999)), "1h");
        assert_eq!(countdown(Duration::from_secs(86_340)), "23h59m");
    }

    #[test]
    fn countdown_days() {
        assert_eq!(countdown(Duration::from_secs(86_400)), "1d");
        assert_eq!(countdown(Duration::from_millis(86_399_999)), "1d");
        assert_eq!(countdown(Duration::from_secs(90_000)), "1d1h");
        assert_eq!(countdown(Duration::from_secs(93_600)), "1d2h");
        assert_eq!(countdown(Duration::from_secs(86_400 + 60)), "1d");
        assert_eq!(
            countdown(Duration::from_secs(2 * 86_400 + 3 * 3600 + 4 * 60)),
            "2d3h"
        );
    }

    #[test]
    fn preview_collapses_whitespace() {
        assert_eq!(preview(""), "");
        assert_eq!(preview("   "), "");
        assert_eq!(preview("hello"), "hello");
        assert_eq!(preview("  hello   world  "), "hello world");
        assert_eq!(preview("a\nb\tc"), "a b c");
        assert_eq!(preview("a\r\nb"), "a b");
        assert_eq!(preview("\n\nfirst\n\nsecond\n"), "first second");
    }

    #[test]
    fn preview_truncates_to_seventy_nine_characters_plus_ellipsis() {
        let exact = "a".repeat(PREVIEW_LENGTH);
        assert_eq!(preview(&exact), exact);
        let longer = "a".repeat(PREVIEW_LENGTH + 1);
        assert_eq!(
            preview(&longer),
            format!("{}…", "a".repeat(PREVIEW_LENGTH - 1))
        );
        let much_longer = "b".repeat(200);
        assert_eq!(preview(&much_longer).chars().count(), PREVIEW_LENGTH);
    }

    #[test]
    fn preview_counts_unicode_characters_not_bytes() {
        let unicode = "я".repeat(PREVIEW_LENGTH + 10);
        let result = preview(&unicode);
        assert_eq!(result.chars().count(), PREVIEW_LENGTH);
        assert_eq!(result, format!("{}…", "я".repeat(PREVIEW_LENGTH - 1)));
        let emoji = "😀".repeat(PREVIEW_LENGTH);
        assert_eq!(preview(&emoji), emoji);
        let longer_emoji = "😀".repeat(PREVIEW_LENGTH + 1);
        assert_eq!(
            preview(&longer_emoji),
            format!("{}…", "😀".repeat(PREVIEW_LENGTH - 1))
        );
    }

    #[test]
    fn preview_collapses_before_measuring_length() {
        let padded = format!("  {}  {}", "a".repeat(38), "b".repeat(38));
        let collapsed = format!("{} {}", "a".repeat(38), "b".repeat(38));
        assert_eq!(preview(&padded), collapsed);
        assert_eq!(preview(&padded).chars().count(), 77);
    }

    #[test]
    fn when_label_shows_countdown_and_sending() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let clock = (now + chrono::Duration::seconds(30))
            .with_timezone(&Local)
            .format("%H:%M")
            .to_string();
        let prompt = scheduled(1, "x", now + chrono::Duration::seconds(30));
        assert_eq!(when_label(&prompt, now), format!("{clock} (in 30s)"));
        let due_now = scheduled(1, "x", now);
        assert_eq!(when_label(&due_now, now), "sending");
        let past = scheduled(1, "x", now - chrono::Duration::seconds(5));
        assert_eq!(when_label(&past, now), "sending");
    }

    #[test]
    fn clock_label_switches_to_weekday_beyond_twenty_hours() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let soon = now + chrono::Duration::hours(20);
        assert_eq!(
            clock_label(soon, now),
            soon.with_timezone(&Local).format("%H:%M").to_string()
        );
        let later = now + chrono::Duration::hours(21);
        assert_eq!(
            clock_label(later, now),
            later.with_timezone(&Local).format("%a %H:%M").to_string()
        );
        let past = now - chrono::Duration::hours(1);
        assert_eq!(
            clock_label(past, now),
            past.with_timezone(&Local).format("%H:%M").to_string()
        );
    }

    #[test]
    fn schedule_list_formats_single_prompt() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let due = now + chrono::Duration::minutes(90);
        let clock = due.with_timezone(&Local).format("%H:%M").to_string();
        let prompts = [scheduled(7, "check the build", due)];
        assert_eq!(
            format_schedule_list(&prompts, now),
            format!(
                "#7  {clock} (in 1h30m)  check the build\n\nCancel one with /schedule cancel <id>, or all with /schedule cancel all."
            )
        );
    }

    #[test]
    fn schedule_list_preserves_order_and_ids() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let prompts = [
            scheduled(2, "second", now + chrono::Duration::seconds(30)),
            scheduled(1, "first", now),
        ];
        let list = format_schedule_list(&prompts, now);
        assert!(list.starts_with("#2  "));
        assert!(list.contains("  second\n#1  sending  first\n"));
        assert!(list.ends_with(
            "\nCancel one with /schedule cancel <id>, or all with /schedule cancel all."
        ));
    }

    #[test]
    fn schedule_list_previews_prompt_text() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let prompts = [scheduled(1, &format!("{}\nmore", "x".repeat(90)), now)];
        let list = format_schedule_list(&prompts, now);
        assert!(list.starts_with("#1  sending  "));
        assert!(list.contains(&"x".repeat(79)));
        assert!(list.contains("…\n"));
        assert!(!list.contains("more"));
    }

    #[test]
    fn schedule_list_marks_future_weekday() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let due = now + chrono::Duration::hours(30);
        let clock = due.with_timezone(&Local).format("%a %H:%M").to_string();
        let list = format_schedule_list(&[scheduled(3, "later", due)], now);
        assert!(list.contains(&format!("#3  {clock} (in 1d6h)  later")));
    }

    #[test]
    fn scheduling_state_starts_idle() {
        let state = SchedulingState::default();
        assert!(!state.loop_enabled);
        assert!(!state.loop_paused);
        assert_eq!(state.loop_prompt, None);
        assert_eq!(state.loop_condition, None);
        assert!(state.scheduled.is_empty());
        assert_eq!(state.loop_status(), None);
        assert_eq!(state.schedule_status(Utc::now()), None);
    }

    #[test]
    fn loop_status_distinguishes_waiting_running_and_paused() {
        let mut state = SchedulingState::default();
        state.loop_enabled = true;
        assert_eq!(
            state.loop_status().as_deref(),
            Some("Loop waiting for a prompt")
        );
        state.loop_prompt = Some("go".to_string());
        assert_eq!(state.loop_status().as_deref(), Some("Loop running"));
        state.loop_paused = true;
        assert_eq!(state.loop_status().as_deref(), Some("Loop paused"));
        state.loop_enabled = false;
        assert_eq!(state.loop_status(), None);
    }

    #[test]
    fn loop_status_shows_iteration_budget_and_condition() {
        let now = Instant::now();
        let mut state = SchedulingState::default();
        state.loop_enabled = true;
        state.loop_prompt = Some("go".to_string());
        state.loop_budget = Some(LoopBudget::new(LoopLimit::Iterations(2), now));
        assert_eq!(
            state.loop_status().as_deref(),
            Some("Loop running · 2 of 2 iterations remaining")
        );
        state.loop_condition = Some(cond(true, "bun test"));
        assert_eq!(
            state.loop_status().as_deref(),
            Some("Loop running · 2 of 2 iterations remaining · until `bun test` succeeds")
        );
    }

    #[test]
    fn loop_status_shows_duration_budget_and_while_condition() {
        let now = Instant::now();
        let mut state = SchedulingState::default();
        state.loop_enabled = true;
        state.loop_budget = Some(LoopBudget::new(
            LoopLimit::Duration(Duration::from_secs(600)),
            now,
        ));
        state.loop_condition = Some(cond(false, "make check"));
        assert_eq!(
            state.loop_status().as_deref(),
            Some("Loop waiting for a prompt · 10 minutes limit · while `make check` succeeds")
        );
    }

    #[test]
    fn loop_status_previews_long_conditions() {
        let mut state = SchedulingState::default();
        state.loop_enabled = true;
        state.loop_condition = Some(cond(false, &"a ".repeat(100)));
        let status = state.loop_status().unwrap();
        assert!(status.contains("while `"));
        assert!(status.contains('…'));
        assert!(status.ends_with("` succeeds"));
    }

    #[test]
    fn schedule_status_shows_the_next_prompt() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let clock = (now + chrono::Duration::seconds(30))
            .with_timezone(&Local)
            .format("%H:%M")
            .to_string();
        let single = format!("Scheduled {clock} (in 30s)");
        let multiple = format!("2 scheduled · next {clock} (in 30s)");
        let mut state = SchedulingState::default();
        state.scheduled = vec![scheduled(1, "one", now + chrono::Duration::seconds(30))];
        assert_eq!(state.schedule_status(now).as_deref(), Some(single.as_str()));
        state
            .scheduled
            .push(scheduled(2, "two", now + chrono::Duration::minutes(5)));
        assert_eq!(
            state.schedule_status(now).as_deref(),
            Some(multiple.as_str())
        );
    }

    #[test]
    fn schedule_status_uses_loaded_prompt_due_order() {
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let mut state = SchedulingState::default();
        state.scheduled = vec![scheduled(2, "later", now + chrono::Duration::minutes(10))];
        assert!(state.schedule_status(now).unwrap().contains("(in 10m)"));
        state.scheduled[0].due = now;
        assert!(
            state
                .schedule_status(now)
                .unwrap()
                .contains("Scheduled sending")
        );
    }
}
