#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1160 lines")
)]
use agent_client_protocol_schema::v1::ToolKind;
use serde_json::Value;

use super::{ToolEntry, omp::file_name};

const MAX_NAMED: usize = 3;
const MAX_PATTERN_CHARS: usize = 60;
const MAX_STATEMENT_CHARS: usize = 96;
const COMPOUND_OPENERS: [&str; 8] = ["for", "while", "until", "if", "case", "select", "{", "[["];
const GENERIC_TITLES: [&str; 5] = ["terminal", "bash", "shell", "run command", "execute_bash"];

pub(crate) fn command_label(command: &str, is_done: bool) -> String {
    command_summary(command, is_done).unwrap_or_else(|| command_line(command))
}

pub(crate) fn command_summary(command: &str, is_done: bool) -> Option<String> {
    let mut steps: Vec<Step> = Vec::new();
    for statement in Splitter::new(command).split()? {
        match role(&statement) {
            Role::Preparation => {}
            Role::Step(step) => merge(&mut steps, step),
            Role::Unknown => return None,
        }
    }
    (!steps.is_empty()).then(|| {
        steps
            .iter()
            .map(|step| step.phrase(is_done))
            .collect::<Vec<_>>()
            .join(" · ")
    })
}

pub(crate) fn untitled_command(tool: &ToolEntry) -> Option<&str> {
    if tool.kind != ToolKind::Execute {
        return None;
    }
    let command = script_of(tool.raw_input.as_ref()?)?;
    title_repeats_command(&tool.title, command).then_some(command)
}

pub(crate) fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

pub(crate) fn cut_to(mut text: String, max_chars: usize) -> String {
    if text.char_indices().nth(max_chars).is_some() {
        let end = text
            .char_indices()
            .nth(max_chars.saturating_sub(1))
            .map_or(0, |(end, _)| end);
        text.truncate(end);
        text.push('…');
    }
    text
}

pub(crate) fn name_list(names: &[String]) -> String {
    let named = names.get(..MAX_NAMED).unwrap_or(names).join(", ");
    match names.len().saturating_sub(MAX_NAMED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

fn script_of(raw_input: &Value) -> Option<&str> {
    let script = match raw_input.get("command")? {
        Value::String(command) => command.as_str(),
        Value::Array(words) => match words.as_slice() {
            [.., flag, script] if matches!(flag.as_str(), Some("-lc" | "-c")) => script.as_str()?,
            _ => return None,
        },
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => return None,
    };
    Some(script.trim()).filter(|script| !script.is_empty())
}

fn title_repeats_command(title: &str, command: &str) -> bool {
    let plain = |text: &str| collapse(&text.replace("\\`", "`").replace('`', ""));
    let title = plain(title);
    let title = title.strip_prefix("$ ").unwrap_or(&title);
    if title.is_empty()
        || GENERIC_TITLES
            .iter()
            .any(|generic| title.eq_ignore_ascii_case(generic))
    {
        return true;
    }
    let opening = plain(first_line(command));
    let command = plain(command);
    title == command
        || title == opening
        || title
            .strip_suffix('…')
            .or_else(|| title.strip_suffix("..."))
            .is_some_and(|start| command.starts_with(start.trim_end()))
        || ["-lc ", "-c "].iter().any(|flag| {
            title.split_once(flag).is_some_and(|(shell, script)| {
                shell.trim_end().ends_with("sh") && script.trim_matches(['\'', '"']) == command
            })
        })
}

fn collapse(text: &str) -> String {
    text.replace("\\\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn command_line(command: &str) -> String {
    let statements = Splitter::new(command).split().unwrap_or_default();
    let mut telling = statements
        .iter()
        .filter(|statement| !matches!(role(statement), Role::Preparation));
    let shown = telling
        .next()
        .or_else(|| statements.first())
        .map_or_else(|| first_line(command), |statement| statement.source);
    let line = cut_to(collapse(without_heredoc_body(shown)), MAX_STATEMENT_CHARS);
    match telling.count() {
        0 => format!("$ {line}"),
        more => format!("$ {line} +{more} more"),
    }
}

fn without_heredoc_body(source: &str) -> &str {
    let Some(operator) = source.find("<<") else {
        return source;
    };
    let end = source
        .split_at(operator)
        .1
        .find('\n')
        .map_or(source.len(), |newline| operator + newline);
    source.split_at(end).0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Read,
    Search,
    List,
    GitStatus,
    GitLog,
    GitDiff,
}

struct Step {
    kind: Kind,
    names: Vec<String>,
    lines: Option<(u64, u64)>,
}

impl Step {
    fn bare(kind: Kind) -> Self {
        Self {
            kind,
            names: Vec::new(),
            lines: None,
        }
    }

    fn phrase(&self, is_done: bool) -> String {
        let (past, present) = match self.kind {
            Kind::Read => ("Read", "Reading"),
            Kind::Search => ("Searched for", "Searching for"),
            Kind::List => ("Listed", "Listing"),
            Kind::GitStatus => ("Checked git status", "Checking git status"),
            Kind::GitLog => ("Looked at the git log", "Looking at the git log"),
            Kind::GitDiff => ("Looked at the git diff", "Looking at the git diff"),
        };
        let verb = if is_done { past } else { present };
        match self.kind {
            Kind::GitStatus | Kind::GitLog | Kind::GitDiff => verb.to_string(),
            Kind::Search => format!("{verb} {}", name_list(&self.names)),
            Kind::List if self.names.is_empty() => format!("{verb} files"),
            Kind::List => format!("{verb} {}", name_list(&self.names)),
            Kind::Read => {
                let files = name_list(&self.names);
                match self.lines.filter(|_| self.names.len() == 1) {
                    Some((first, last)) if first == last => format!("{verb} {files} line {first}"),
                    Some((first, last)) => format!("{verb} {files} lines {first}–{last}"),
                    None => format!("{verb} {files}"),
                }
            }
        }
    }
}

enum Role {
    Preparation,
    Step(Step),
    Unknown,
}

fn merge(steps: &mut Vec<Step>, step: Step) {
    match steps.iter_mut().find(|known| known.kind == step.kind) {
        Some(known) => {
            if known.lines != step.lines {
                known.lines = None;
            }
            for name in step.names {
                if !known.names.contains(&name) {
                    known.names.push(name);
                }
            }
        }
        None => steps.push(step),
    }
}

fn role(statement: &Statement) -> Role {
    let Some((first, filters)) = statement.stages.split_first() else {
        return Role::Unknown;
    };
    if statement.stages.iter().any(|stage| stage.writes) {
        return Role::Unknown;
    }
    let assigned = first
        .words
        .iter()
        .take_while(|word| is_assignment(word))
        .count();
    let (assignments, words) = first.words.split_at(assigned);
    if assignments.iter().any(|word| runs_a_command(word)) {
        return Role::Unknown;
    }
    let Some((program, arguments)) = words.split_first() else {
        return if filters.is_empty() {
            Role::Preparation
        } else {
            Role::Unknown
        };
    };
    let program = file_name(program);
    if filters.is_empty() && is_preparation(program, arguments) {
        return Role::Preparation;
    }
    if !filters.iter().all(is_filter) {
        return Role::Unknown;
    }
    step(program, arguments).map_or(Role::Unknown, Role::Step)
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let name = name.strip_suffix('+').unwrap_or(name);
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn runs_a_command(word: &str) -> bool {
    word.contains("$(") || word.contains('`')
}

fn is_preparation(program: &str, arguments: &[String]) -> bool {
    match program {
        "cd" | "export" | "set" | "true" | "sleep" => true,
        "echo" => is_separator(arguments),
        _ => false,
    }
}

fn is_separator(arguments: &[String]) -> bool {
    if arguments.iter().any(|word| runs_a_command(word)) {
        return false;
    }
    let mut words = arguments
        .iter()
        .map(String::as_str)
        .skip_while(|word| matches!(*word, "-e" | "-n" | "-E"));
    let is_symbols = |word: &str| !word.chars().any(char::is_alphanumeric);
    words.next().is_none_or(|first| {
        let first = first.trim_start_matches("\\n").trim_start();
        ["--", "==", "##"]
            .iter()
            .any(|mark| first.starts_with(mark))
            || (is_symbols(first) && words.all(is_symbols))
    })
}

fn is_filter(stage: &Stage) -> bool {
    let Some((program, arguments)) = stage.words.split_first() else {
        return false;
    };
    match file_name(program) {
        "head" | "tail" | "cut" | "uniq" | "wc" | "tr" | "grep" | "jq" | "cat" | "less"
        | "column" => true,
        "sed" => !edits_in_place(&Arguments::new(arguments, "efl", &["expression", "file"])),
        "sort" => !Arguments::new(arguments, "oktST", &["output"]).has("o", &["output"]),
        "awk" => !arguments.iter().any(|argument| awk_writes(argument)),
        _ => false,
    }
}

fn step(program: &str, words: &[String]) -> Option<Step> {
    match program {
        "cat" | "less" => read_operands(Arguments::new(words, "", &[])),
        "head" | "tail" => read_operands(Arguments::new(words, "nc", &["lines", "bytes"])),
        "nl" => read_operands(Arguments::new(words, "bdfhilnsvw", &[])),
        "bat" => read_operands(Arguments::new(
            words,
            "Hlrm",
            &[
                "line-range",
                "language",
                "theme",
                "style",
                "highlight-line",
                "map-syntax",
            ],
        )),
        "sed" => sed(words),
        "awk" => awk(words),
        "grep" | "egrep" | "fgrep" => search(words, &GREP_OPTIONS),
        "rg" => {
            let arguments = Arguments::new(words, RG_OPTIONS.short, RG_OPTIONS.long);
            if arguments.has("", &["files"]) {
                listed(&arguments.operands)
            } else {
                search(words, &RG_OPTIONS)
            }
        }
        "ag" => search(words, &AG_OPTIONS),
        "fd" => fd(words),
        "find" => find(words),
        "ls" => listed(&Arguments::new(words, "IwT", &[]).operands),
        "tree" => {
            let arguments = Arguments::new(words, "LIPHo", &[]);
            if arguments.has("o", &[]) {
                None
            } else {
                listed(&arguments.operands)
            }
        }
        "git" => git(words),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
enum Flag<'a> {
    Short(char),
    Long(&'a str),
}

struct Arguments<'a> {
    flags: Vec<(Flag<'a>, Option<&'a str>)>,
    operands: Vec<&'a str>,
    before_dashes: Option<usize>,
}

impl<'a> Arguments<'a> {
    fn new(words: &'a [String], short_with_value: &str, long_with_value: &[&str]) -> Self {
        let mut arguments = Self {
            flags: Vec::new(),
            operands: Vec::new(),
            before_dashes: None,
        };
        let mut words = words.iter().map(String::as_str);
        while let Some(word) = words.next() {
            if arguments.before_dashes.is_some() {
                arguments.operands.push(word);
            } else if word == "--" {
                arguments.before_dashes = Some(arguments.operands.len());
            } else if let Some(long) = word.strip_prefix("--") {
                let flag = match long.split_once('=') {
                    Some((name, value)) => (Flag::Long(name), Some(value)),
                    None => (
                        Flag::Long(long),
                        long_with_value
                            .contains(&long)
                            .then(|| words.next())
                            .flatten(),
                    ),
                };
                arguments.flags.push(flag);
            } else if let Some(cluster) = word.strip_prefix('-').filter(|rest| !rest.is_empty()) {
                let mut letters = cluster.chars();
                while let Some(letter) = letters.next() {
                    if short_with_value.contains(letter) {
                        let attached = letters.as_str();
                        let value = if attached.is_empty() {
                            words.next()
                        } else {
                            Some(attached)
                        };
                        arguments.flags.push((Flag::Short(letter), value));
                        break;
                    }
                    arguments.flags.push((Flag::Short(letter), None));
                }
            } else {
                arguments.operands.push(word);
            }
        }
        arguments
    }

    fn has(&self, short: &str, long: &[&str]) -> bool {
        self.flags
            .iter()
            .any(|(flag, _)| flag.is_among(short, long))
    }

    fn values(&self, short: &str, long: &[&str]) -> impl Iterator<Item = &'a str> {
        self.flags
            .iter()
            .filter(move |(flag, _)| flag.is_among(short, long))
            .filter_map(|(_, value)| *value)
    }
}

impl Flag<'_> {
    fn is_among(self, short: &str, long: &[&str]) -> bool {
        match self {
            Flag::Short(letter) => short.contains(letter),
            Flag::Long(name) => long.contains(&name),
        }
    }
}

fn unique_names<'a>(paths: impl IntoIterator<Item = &'a str>) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for path in paths {
        let name = file_name(path);
        if name.contains(['$', '`']) {
            return None;
        }
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    Some(names)
}

fn read<'a>(paths: impl IntoIterator<Item = &'a str>, lines: Option<(u64, u64)>) -> Option<Step> {
    let names = unique_names(paths.into_iter().filter(|path| *path != "-"))?;
    (!names.is_empty()).then_some(Step {
        kind: Kind::Read,
        names,
        lines,
    })
}

fn read_operands(arguments: Arguments) -> Option<Step> {
    read(arguments.operands, None)
}

fn listed(paths: &[&str]) -> Option<Step> {
    let names = unique_names(
        paths
            .iter()
            .copied()
            .filter(|path| !matches!(*path, "." | "./")),
    )?;
    Some(Step {
        kind: Kind::List,
        names,
        lines: None,
    })
}

fn edits_in_place(arguments: &Arguments) -> bool {
    arguments.has("iI", &["in-place"])
}

fn sed(words: &[String]) -> Option<Step> {
    let arguments = Arguments::new(words, "efl", &["expression", "file"]);
    if edits_in_place(&arguments) || !arguments.has("n", &["quiet", "silent"]) {
        return None;
    }
    let mut scripts = arguments.values("e", &["expression"]).collect::<Vec<_>>();
    let mut files = arguments.operands.as_slice();
    if scripts.is_empty() && !arguments.has("f", &["file"]) {
        let (script, rest) = files.split_first()?;
        scripts.push(script);
        files = rest;
    }
    let lines = match scripts.as_slice() {
        [script] => line_range(script),
        _ => None,
    };
    read(files.iter().copied(), lines)
}

fn line_range(script: &str) -> Option<(u64, u64)> {
    let lines = script.strip_suffix('p')?;
    let (first, last) = lines.split_once(',').unwrap_or((lines, lines));
    Some((first.parse().ok()?, last.parse().ok()?))
}

fn awk(words: &[String]) -> Option<Step> {
    let arguments = Arguments::new(
        words,
        "Fvfi",
        &["field-separator", "assign", "file", "include"],
    );
    if arguments.has("i", &["include"]) {
        return None;
    }
    let mut files = arguments.operands.as_slice();
    if !arguments.has("f", &["file"]) {
        let (program, rest) = files.split_first()?;
        if awk_writes(program) {
            return None;
        }
        files = rest;
    }
    read(
        files.iter().copied().filter(|file| !is_assignment(file)),
        None,
    )
}

fn awk_writes(program: &str) -> bool {
    program.contains("system(")
        || program.split("print").skip(1).any(|after| {
            after
                .split([';', '}', '\n'])
                .next()
                .is_some_and(|printed| printed.contains(['>', '|']))
        })
}

struct SearchOptions {
    short: &'static str,
    long: &'static [&'static str],
}

const GREP_OPTIONS: SearchOptions = SearchOptions {
    short: "efmABCdD",
    long: &[
        "regexp",
        "file",
        "max-count",
        "after-context",
        "before-context",
        "context",
        "directories",
        "devices",
        "label",
        "include",
        "exclude",
        "exclude-dir",
    ],
};

const RG_OPTIONS: SearchOptions = SearchOptions {
    short: "efgtTmABCMjdEr",
    long: &[
        "regexp",
        "file",
        "glob",
        "iglob",
        "type",
        "type-not",
        "type-add",
        "max-count",
        "max-columns",
        "max-depth",
        "max-filesize",
        "after-context",
        "before-context",
        "context",
        "context-separator",
        "path-separator",
        "threads",
        "encoding",
        "replace",
        "sort",
        "sortr",
        "color",
        "colors",
    ],
};

const AG_OPTIONS: SearchOptions = SearchOptions {
    short: "ABCGm",
    long: &["after", "before", "context", "ignore", "depth", "max-count"],
};

fn search(words: &[String], options: &SearchOptions) -> Option<Step> {
    let arguments = Arguments::new(words, options.short, options.long);
    let mut patterns = arguments.values("e", &["regexp"]).collect::<Vec<_>>();
    let mut paths = arguments.operands.as_slice();
    if patterns.is_empty() {
        if arguments.has("f", &["file"]) {
            return None;
        }
        let (pattern, rest) = paths.split_first()?;
        patterns.push(pattern);
        paths = rest;
    }
    let used = arguments.operands.len() - paths.len();
    if let Some(dashes) = arguments.before_dashes
        && dashes >= used
        && let Some(after_dashes) = arguments.operands.get(dashes..)
        && !after_dashes.is_empty()
    {
        paths = after_dashes;
    }
    Some(found(&patterns.join("|"), paths))
}

fn found(pattern: &str, paths: &[&str]) -> Step {
    let pattern = cut_to(
        pattern.replace("\\|", "|").replace('\n', " "),
        MAX_PATTERN_CHARS,
    );
    let place = match paths {
        [] | ["." | "./"] => String::new(),
        [path] => format!(" in {}", file_name(path)),
        paths => format!(" in {} places", paths.len()),
    };
    Step {
        kind: Kind::Search,
        names: vec![format!("“{pattern}”{place}")],
        lines: None,
    }
}

fn fd(words: &[String]) -> Option<Step> {
    let arguments = Arguments::new(
        words,
        "etdEcSoxX",
        &[
            "extension",
            "type",
            "max-depth",
            "min-depth",
            "exclude",
            "color",
            "threads",
            "size",
            "owner",
            "search-path",
            "base-directory",
            "max-results",
            "changed-within",
            "changed-before",
        ],
    );
    if arguments.has("xX", &["exec", "exec-batch"]) {
        return None;
    }
    match arguments.operands.split_first() {
        Some((&pattern, paths)) if !matches!(pattern, "" | ".") => Some(found(pattern, paths)),
        Some((_, paths)) => listed(paths),
        None => listed(&[]),
    }
}

fn find(words: &[String]) -> Option<Step> {
    let mut words = words
        .iter()
        .map(String::as_str)
        .skip_while(|word| matches!(*word, "-H" | "-L" | "-P"))
        .peekable();
    let mut paths = Vec::new();
    while let Some(path) =
        words.next_if(|word| !word.starts_with('-') && !matches!(*word, "(" | ")" | "!"))
    {
        paths.push(path);
    }
    let mut patterns = Vec::new();
    while let Some(word) = words.next() {
        match word {
            "-delete" | "-exec" | "-execdir" | "-ok" | "-okdir" | "-fls" => return None,
            "-name" | "-iname" => patterns.extend(words.next()),
            _ if word.starts_with("-fprint") => return None,
            _ => {}
        }
    }
    if patterns.is_empty() {
        listed(&paths)
    } else {
        Some(found(&patterns.join("|"), &paths))
    }
}

fn git(mut words: &[String]) -> Option<Step> {
    while let Some((option, rest)) = words.split_first()
        && option.starts_with('-')
    {
        words = match option.as_str() {
            "-C" | "-c" => rest.get(1..)?,
            _ => rest,
        };
    }
    let (subcommand, rest) = words.split_first()?;
    let writes_a_file = || rest.iter().any(|word| word.starts_with("--output"));
    match subcommand.as_str() {
        "status" => Some(Step::bare(Kind::GitStatus)),
        "log" if !writes_a_file() => Some(Step::bare(Kind::GitLog)),
        "diff" if !writes_a_file() => Some(Step::bare(Kind::GitDiff)),
        "grep" => search(rest, &GREP_OPTIONS),
        "show" => {
            let paths = Arguments::new(rest, "", &[])
                .operands
                .iter()
                .map(|revision| revision.split_once(':').map(|(_, path)| path))
                .collect::<Option<Vec<_>>>()?;
            read(paths, None)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Stage {
    words: Vec<String>,
    writes: bool,
}

impl Stage {
    fn is_empty(&self) -> bool {
        self.words.is_empty() && !self.writes
    }
}

struct Statement<'a> {
    source: &'a str,
    stages: Vec<Stage>,
}

enum Redirect {
    Output,
    Input,
    HereString,
    Heredoc { strips_tabs: bool },
}

struct Heredoc {
    delimiter: String,
    strips_tabs: bool,
}

struct Splitter<'a> {
    command: &'a str,
    position: usize,
    statements: Vec<Statement<'a>>,
    stages: Vec<Stage>,
    stage: Stage,
    word: Option<String>,
    redirect: Option<Redirect>,
    heredocs: Vec<Heredoc>,
    start: Option<usize>,
    source_end: Option<usize>,
    is_compound: bool,
}

impl<'a> Splitter<'a> {
    fn new(command: &'a str) -> Self {
        Self {
            command,
            position: 0,
            statements: Vec::new(),
            stages: Vec::new(),
            stage: Stage::default(),
            word: None,
            redirect: None,
            heredocs: Vec::new(),
            start: None,
            source_end: None,
            is_compound: false,
        }
    }

    fn split(mut self) -> Option<Vec<Statement<'a>>> {
        while !self.is_compound
            && let Some(character) = self.rest().chars().next()
        {
            let at = self.position;
            self.position += character.len_utf8();
            match character {
                ' ' | '\t' | '\r' => self.end_word(),
                '\n' => self.end_line(at)?,
                '#' if self.word.is_none() => self.skip_comment(at),
                '\\' => self.escaped(at)?,
                '\'' => self.single_quoted(at)?,
                '"' => self.double_quoted(at)?,
                '`' => self.enclosed(at, self.position, b'`')?,
                '$' => self.dollar(at)?,
                ';' => self.end_statement(at)?,
                '&' => {
                    if self.take('>') {
                        self.take('>');
                        self.end_word();
                        self.start.get_or_insert(at);
                        self.expect_target(Redirect::Output)?;
                    } else {
                        self.take('&');
                        self.end_statement(at)?;
                    }
                }
                '|' => {
                    if self.take('|') {
                        self.end_statement(at)?;
                    } else {
                        self.take('&');
                        self.end_stage()?;
                    }
                }
                '>' => self.output_redirect(at)?,
                '<' => self.input_redirect(at)?,
                '(' if self.word.is_none() && self.stage.words.is_empty() => {
                    self.start.get_or_insert(at);
                    self.is_compound = true;
                }
                '(' | ')' => return None,
                _ => self.word_at(at).push(character),
            }
        }
        self.finish()
    }

    fn finish(mut self) -> Option<Vec<Statement<'a>>> {
        self.end_word();
        if !self.is_compound {
            if !self.heredocs.is_empty() {
                return None;
            }
            self.end_statement(self.command.len())?;
        }
        if self.is_compound {
            let rest = self.command.get(self.start?..)?;
            self.statements.push(Statement {
                source: rest.lines().next().unwrap_or(rest),
                stages: Vec::new(),
            });
        }
        Some(self.statements)
    }

    fn rest(&self) -> &'a str {
        self.command.get(self.position..).unwrap_or_default()
    }

    fn take(&mut self, expected: char) -> bool {
        let is_next = self.rest().starts_with(expected);
        if is_next {
            self.position += expected.len_utf8();
        }
        is_next
    }

    fn word_at(&mut self, at: usize) -> &mut String {
        self.start.get_or_insert(at);
        self.word.get_or_insert_default()
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else {
            return;
        };
        match self.redirect.take() {
            Some(Redirect::Output) => self.stage.writes |= word != "/dev/null",
            Some(Redirect::Heredoc { strips_tabs }) => self.heredocs.push(Heredoc {
                delimiter: word,
                strips_tabs,
            }),
            Some(Redirect::HereString) => {}
            Some(Redirect::Input) | None => {
                self.is_compound |=
                    self.stage.words.is_empty() && COMPOUND_OPENERS.contains(&word.as_str());
                self.stage.words.push(word);
            }
        }
    }

    fn end_stage(&mut self) -> Option<()> {
        self.end_word();
        if self.is_compound {
            return Some(());
        }
        if self.redirect.is_some() || self.stage.is_empty() {
            return None;
        }
        self.stages.push(std::mem::take(&mut self.stage));
        Some(())
    }

    fn end_statement(&mut self, at: usize) -> Option<()> {
        self.end_word();
        if self.is_compound {
            return Some(());
        }
        if self.redirect.is_some() {
            return None;
        }
        if !self.stage.is_empty() {
            self.stages.push(std::mem::take(&mut self.stage));
        } else if !self.stages.is_empty() {
            return None;
        }
        let start = self.start.take();
        let end = self.source_end.take().unwrap_or(at);
        if !self.stages.is_empty() {
            self.statements.push(Statement {
                source: self.command.get(start?..end)?.trim_end(),
                stages: std::mem::take(&mut self.stages),
            });
        }
        Some(())
    }

    fn end_line(&mut self, at: usize) -> Option<()> {
        self.end_word();
        if self.is_compound {
            return Some(());
        }
        let continues_a_pipeline = self.stage.is_empty() && !self.stages.is_empty();
        if !continues_a_pipeline {
            self.end_statement(at)?;
        }
        for heredoc in self.heredocs.drain(..) {
            self.position = after_heredoc(self.command, self.position, &heredoc)?;
        }
        Some(())
    }

    fn skip_comment(&mut self, at: usize) {
        if self.start.is_some() {
            self.source_end.get_or_insert(at);
        }
        let rest = self.rest();
        self.position += rest.find('\n').unwrap_or(rest.len());
    }

    fn escaped(&mut self, at: usize) -> Option<()> {
        let next = self.rest().chars().next()?;
        self.position += next.len_utf8();
        if next != '\n' {
            self.word_at(at).push(next);
        }
        Some(())
    }

    fn single_quoted(&mut self, at: usize) -> Option<()> {
        let (quoted, _) = self.rest().split_once('\'')?;
        self.position += quoted.len() + 1;
        self.word_at(at).push_str(quoted);
        Some(())
    }

    fn double_quoted(&mut self, at: usize) -> Option<()> {
        let end = closing(self.command, self.position, b'"')?;
        let quoted = self.command.get(self.position..end)?;
        self.position = end + 1;
        let word = self.word_at(at);
        let mut characters = quoted.chars().peekable();
        while let Some(character) = characters.next() {
            if character != '\\' {
                word.push(character);
                continue;
            }
            match characters.next_if(|next| matches!(next, '"' | '\\' | '$' | '`' | '\n')) {
                Some('\n') => {}
                Some(escaped) => word.push(escaped),
                None => word.push(character),
            }
        }
        Some(())
    }

    fn enclosed(&mut self, at: usize, from: usize, close: u8) -> Option<()> {
        let end = closing(self.command, from, close)?;
        let source = self.command.get(at..=end)?;
        self.position = end + 1;
        self.word_at(at).push_str(source);
        Some(())
    }

    fn dollar(&mut self, at: usize) -> Option<()> {
        match self.rest().bytes().next() {
            Some(b'(') => self.enclosed(at, self.position + 1, b')'),
            Some(b'{') => self.enclosed(at, self.position + 1, b'}'),
            Some(b'\'') => {
                let bytes = self.command.as_bytes();
                let mut end = self.position + 1;
                loop {
                    match bytes.get(end)? {
                        b'\\' => end += 2,
                        b'\'' => break,
                        _ => end += 1,
                    }
                }
                let quoted = self.command.get(self.position + 1..end)?;
                self.position = end + 1;
                self.word_at(at).push_str(quoted);
                Some(())
            }
            _ => {
                self.word_at(at).push('$');
                Some(())
            }
        }
    }

    fn expect_target(&mut self, redirect: Redirect) -> Option<()> {
        if self.redirect.is_some() {
            return None;
        }
        self.redirect = Some(redirect);
        Some(())
    }

    fn start_redirect(&mut self, at: usize) {
        let is_descriptor = self
            .word
            .as_ref()
            .is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_digit()));
        if is_descriptor {
            self.word = None;
        }
        self.end_word();
        self.start.get_or_insert(at);
    }

    fn skip_descriptor(&mut self) -> bool {
        let rest = self.rest();
        let length = rest.len()
            - rest
                .trim_start_matches(|next: char| next.is_ascii_digit() || next == '-')
                .len();
        self.position += length;
        length > 0
    }

    fn output_redirect(&mut self, at: usize) -> Option<()> {
        self.start_redirect(at);
        if !self.take('>') {
            self.take('|');
        }
        if self.take('&') && self.skip_descriptor() {
            return Some(());
        }
        if self.rest().starts_with('(') {
            return None;
        }
        self.expect_target(Redirect::Output)
    }

    fn input_redirect(&mut self, at: usize) -> Option<()> {
        self.start_redirect(at);
        let redirect = if self.take('<') {
            if self.take('<') {
                Redirect::HereString
            } else {
                Redirect::Heredoc {
                    strips_tabs: self.take('-'),
                }
            }
        } else if self.rest().starts_with('(') {
            return None;
        } else if self.take('&') {
            self.skip_descriptor();
            return Some(());
        } else if self.take('>') {
            Redirect::Output
        } else {
            Redirect::Input
        };
        self.expect_target(redirect)
    }
}

fn closing(command: &str, from: usize, close: u8) -> Option<usize> {
    let bytes = command.as_bytes();
    let is_code = matches!(close, b')' | b'}');
    let mut heredocs: Vec<Heredoc> = Vec::new();
    let mut at = from;
    while let Some(&byte) = bytes.get(at) {
        if byte == close {
            return Some(at);
        }
        at = match (byte, bytes.get(at + 1)) {
            (b'\\', _) => at + 2,
            (b'\'', _) if is_code => at + command.get(at + 1..)?.find('\'')? + 2,
            (b'"' | b'`', _) if is_code => closing(command, at + 1, byte)? + 1,
            (b'`', _) if close == b'"' => closing(command, at + 1, byte)? + 1,
            (b'$', Some(b'(')) => closing(command, at + 2, b')')? + 1,
            (b'(', _) if close == b')' => closing(command, at + 1, b')')? + 1,
            (b'<', Some(b'<')) if close == b')' => {
                if bytes.get(at + 2) == Some(&b'<') {
                    at + 3
                } else {
                    heredocs.extend(heredoc_after(command, at + 2));
                    at + 2
                }
            }
            (b'\n', _) if !heredocs.is_empty() => {
                let mut after = at + 1;
                for heredoc in heredocs.drain(..) {
                    after = after_heredoc(command, after, &heredoc)?;
                }
                after
            }
            _ => at + 1,
        };
    }
    None
}

fn heredoc_after(command: &str, from: usize) -> Option<Heredoc> {
    let rest = command.get(from..)?;
    let (rest, strips_tabs) = match rest.strip_prefix('-') {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    let rest = rest.trim_start_matches([' ', '\t']);
    let quoted = rest.strip_prefix(['\'', '"', '\\']);
    let word = quoted.unwrap_or(rest);
    if quoted.is_none()
        && !word.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
    {
        return None;
    }
    let delimiter = word
        .split(|next: char| !(next.is_alphanumeric() || next == '_' || next == '-'))
        .next()
        .filter(|delimiter| !delimiter.is_empty())?;
    Some(Heredoc {
        delimiter: delimiter.to_string(),
        strips_tabs,
    })
}

fn after_heredoc(command: &str, from: usize, heredoc: &Heredoc) -> Option<usize> {
    let mut end = from;
    for line in command.get(from..)?.split_inclusive('\n') {
        end += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let line = if heredoc.strips_tabs {
            line.trim_start_matches('\t')
        } else {
            line
        };
        if line == heredoc.delimiter {
            return Some(end);
        }
    }
    None
}

#[cfg(test)]
mod tests;
