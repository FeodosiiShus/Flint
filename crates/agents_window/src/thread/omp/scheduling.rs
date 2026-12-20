//! omp's `/loop`, `/queue` and `/schedule`, which its terminal runs itself
//! (`interactive-mode.ts`, `loop-limit.ts`, `loop-condition.ts` and
//! `scheduled-prompts.ts`): Flint runs them over ACP the same way.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use chrono::{DateTime, Local, Utc};
use gpui::{AppContext as _, Context, Task};

use super::super::{AgentThread, ThreadEntry, ThreadStatus};

/// How long the terminal waits after an answer before sending the loop's
/// prompt again, so that Esc can stop it in between.
pub const LOOP_DELAY: Duration = Duration::from_millis(800);
/// omp's `loop.conditionTimeoutMs`.
const CONDITION_TIMEOUT: Duration = Duration::from_secs(30);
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
            return Ok((
                Some(LoopLimit::Duration(Duration::from_secs(duration * seconds))),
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
        total += amount * seconds;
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

#[allow(clippy::disallowed_methods)]
fn run_condition_in_shell(command: &str, directory: &Path) -> Result<ConditionExit> {
    let mut child = util::command::new_std_command("sh")
        .arg("-c")
        .arg(command)
        .current_dir(directory)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {command}"))?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            let output = child.wait_with_output()?;
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            return Ok(ConditionExit::Exited {
                code: output.status.code(),
                output: text,
            });
        }
        if started.elapsed() >= CONDITION_TIMEOUT {
            child.kill()?;
            child.wait()?;
            return Ok(ConditionExit::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(50));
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
                deadline: now + length,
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
        return Ok(now.with_timezone(&Utc) + chrono::Duration::seconds(seconds as i64));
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
    let milliseconds = remaining.as_millis() as u64;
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
    fn arm_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.omp.scheduling.scheduled.first() else {
            self.omp.scheduling._schedule_timer = Task::ready(());
            return;
        };
        let delay = (next.due - Utc::now()).to_std().unwrap_or_default();
        self.omp.scheduling._schedule_timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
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

    /// A message for after the agent yields, as Ctrl+Enter sends it in the
    /// terminal: omp holds it as a follow-up, other agents get it once the
    /// turn ends.
    pub fn send_follow_up(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let in_turn = matches!(
            self.status,
            ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval
        );
        if !in_turn {
            self.send(text, cx);
            return;
        }
        self.entries.push(ThreadEntry::User {
            text: text.clone().into(),
        });
        if self.harness == crate::harness::Harness::Omp && self.supports_steering {
            self.steer_as(text, Some("followUp"), cx);
        } else {
            self.queue(text);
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
}
