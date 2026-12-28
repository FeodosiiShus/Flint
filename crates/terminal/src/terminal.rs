#![forbid(clippy::excessive_nesting, clippy::let_underscore_must_use)]
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 8174 lines")
)]
mod alacritty;
mod file_links;
mod mappings;
mod process_ended;
mod pty_info;
pub mod terminal_settings;
#[cfg(not(windows))]
use anyhow::Context as _;
use anyhow::{Result, bail};
use futures_lite::future::yield_now;
use log::trace;

use futures::{
    FutureExt,
    channel::mpsc::{UnboundedReceiver, unbounded},
};

use alacritty_terminal::grid::Dimensions as _;
use itertools::Itertools as _;
use mappings::mouse::{
    alt_scroll, grid_point, grid_point_and_side, mouse_button_report, mouse_moved_report,
    scroll_report,
};

use async_channel::Sender;
use collections::{HashMap, VecDeque};
use futures::StreamExt;
use pty_info::{ProcessIdGetter, PtyProcessInfo};
use serde::{Deserialize, Serialize};
use settings::Settings;
use terminal_settings::{AlternateScroll, CursorShape as SettingsCursorShape, TerminalSettings};
use theme::{ActiveTheme, Theme};
use urlencoding;
use util::{
    ResultExt as _,
    paths::PathStyle,
    shell::{Shell, ShellKind},
    truncate_and_trailoff,
};

use std::{
    borrow::Cow,
    cmp,
    fmt::{self, Display, Formatter},
    ops::{BitOr, BitOrAssign, Deref, Range as StdRange},
    path::{Path, PathBuf},
    process::ExitStatus,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use thiserror::Error;
use vte::ansi::{Attr, Handler, Processor, StdSyncHandler};
pub use vte::ansi::{Color, NamedColor, Rgb};

use gpui::{
    App, AppContext as _, BackgroundExecutor, Bounds, ClipboardItem, Context, EventEmitter, Hsla,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point as GpuiPoint, Rgba, ScrollWheelEvent, Size, Task, TouchPhase, Window, actions, black, px,
};

#[cfg(not(windows))]
use crate::alacritty::current_child_signal_mask;
use crate::alacritty::{
    AlacrittyCell, AlacrittyGridIterator, AlacrittyHyperlink, AlacrittySearch, AlacrittyTerm,
    AlacrittyTermConfig, AlacrittyTermLock, HyperlinkMatch, PtySender, RegexSearches, apply_config,
    clear_saved_screen, content_text, display_offset, display_only_term_config,
    find_from_terminal_point, full_content_range, is_alternate_screen, last_non_empty_lines,
    make_content, new_term, open_pty, pty_options, pty_term_config, resize, restore_selection,
    screen_lines, scroll_display, scroll_to_point, search_matches, selection_text,
    set_default_cursor_style, set_selection as set_term_selection, shrink_to_used,
    snapshot_selection, spawn_event_loop, toggle_vi_mode as toggle_term_vi_mode, total_lines,
    update_selection as update_term_selection, update_selection_to_vi_cursor,
    update_vi_cursor_for_scroll, vi_goto_point, vi_motion,
};
use crate::mappings::colors::to_vte_rgb;
use crate::mappings::keys::to_esc_str;

/// Process-wide flag set by headless hosts (e.g. the eval CLI) that have no
/// controlling TTY. In such sandboxes PTY allocation and acquiring a
/// controlling terminal fail with `ENOTTY`, so when this is set terminals run
/// their command as a plain subprocess with piped output instead of through a
/// PTY. The normal editor leaves it unset to preserve the interactive PTY
/// experience.
#[derive(Clone, Copy, Default)]
pub struct HeadlessTerminal(pub bool);

impl gpui::Global for HeadlessTerminal {}

impl HeadlessTerminal {
    pub fn is_enabled(cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|headless| headless.0)
    }
}

#[derive(Clone, Copy, Debug)]
enum Scroll {
    Delta(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug)]
enum ViMotion {
    Up,
    Down,
    Left,
    Right,
    First,
    Last,
    FirstOccupied,
    High,
    Middle,
    Low,
    WordLeft,
    WordRight,
    WordRightEnd,
    Bracket,
    ParagraphUp,
    ParagraphDown,
}

#[derive(Clone, Debug)]
pub struct Search {
    search: AlacrittySearch,
}

#[derive(Clone, Debug)]
struct Selection {
    ty: SelectionType,
    start: SelectionAnchor,
    end: SelectionAnchor,
    head: Point,
}

#[derive(Clone, Copy, Debug)]
struct SelectionAnchor {
    point: Point,
    side: SelectionSide,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SelectionSide {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SelectionType {
    Simple,
    Semantic,
    Lines,
}

impl Selection {
    fn new(selection_type: SelectionType, point: Point, side: SelectionSide) -> Self {
        let anchor = SelectionAnchor { point, side };
        Self {
            ty: selection_type,
            start: anchor,
            end: anchor,
            head: point,
        }
    }

    fn simple_range(range: Range) -> Self {
        let mut selection = Self::new(SelectionType::Simple, range.start(), SelectionSide::Left);
        selection.update(range.end(), SelectionSide::Right);
        selection
    }

    fn update(&mut self, point: Point, side: SelectionSide) {
        self.end = SelectionAnchor { point, side };
        self.head = point;
    }
}

pub fn is_default_background_color(color: Color) -> bool {
    matches!(color, Color::Named(NamedColor::Background))
}

pub fn is_app_chosen_exact_color(color: Color) -> bool {
    matches!(color, Color::Spec(_) | Color::Indexed(16..=255))
}

pub type AnsiSpans = Vec<(StdRange<usize>, Option<Color>)>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedAnsiText {
    pub text: String,
    pub foreground_spans: AnsiSpans,
    pub background_spans: AnsiSpans,
}

pub fn parse_ansi_text(input: &[u8]) -> ParsedAnsiText {
    let mut handler = StyledAnsiTextHandler::default();
    let mut processor = Processor::<StdSyncHandler>::default();
    processor.advance(&mut handler, input);
    handler.finish()
}

pub fn strip_ansi_text(input: &[u8]) -> String {
    let mut handler = PlainAnsiTextHandler::default();
    let mut processor = Processor::<StdSyncHandler>::default();
    processor.advance(&mut handler, input);
    handler.text
}

#[derive(Default)]
struct StyledAnsiTextHandler {
    text: String,
    foreground_spans: AnsiSpans,
    background_spans: AnsiSpans,
    current_foreground_range_start: usize,
    current_background_range_start: usize,
    current_foreground_color: Option<Color>,
    current_background_color: Option<Color>,
}

impl StyledAnsiTextHandler {
    fn finish(mut self) -> ParsedAnsiText {
        if self.current_foreground_range_start < self.text.len() {
            self.foreground_spans.push((
                self.current_foreground_range_start..self.text.len(),
                self.current_foreground_color,
            ));
        }

        if self.current_background_range_start < self.text.len() {
            self.background_spans.push((
                self.current_background_range_start..self.text.len(),
                self.current_background_color,
            ));
        }

        ParsedAnsiText {
            text: self.text,
            foreground_spans: self.foreground_spans,
            background_spans: self.background_spans,
        }
    }

    fn break_foreground_span(&mut self, color: Option<Color>) {
        self.foreground_spans.push((
            self.current_foreground_range_start..self.text.len(),
            self.current_foreground_color,
        ));
        self.current_foreground_color = color;
        self.current_foreground_range_start = self.text.len();
    }

    fn break_background_span(&mut self, color: Option<Color>) {
        self.background_spans.push((
            self.current_background_range_start..self.text.len(),
            self.current_background_color,
        ));
        self.current_background_color = color;
        self.current_background_range_start = self.text.len();
    }
}

impl Handler for StyledAnsiTextHandler {
    fn input(&mut self, c: char) {
        self.text.push(c);
    }

    fn linefeed(&mut self) {
        self.text.push('\n');
    }

    fn put_tab(&mut self, count: u16) {
        self.text.extend(std::iter::repeat_n('\t', count as usize));
    }

    fn terminal_attribute(&mut self, attr: Attr) {
        match attr {
            Attr::Foreground(color) => {
                self.break_foreground_span(Some(color));
            }
            Attr::Background(color) => {
                self.break_background_span(Some(color));
            }
            Attr::Reset => {
                self.break_foreground_span(None);
                self.break_background_span(None);
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct PlainAnsiTextHandler {
    text: String,
    line_start: usize,
}

impl Handler for PlainAnsiTextHandler {
    fn input(&mut self, c: char) {
        self.text.push(c);
    }

    fn linefeed(&mut self) {
        self.text.push('\n');
        self.line_start = self.text.len();
    }

    fn carriage_return(&mut self) {
        self.text.truncate(self.line_start);
    }

    fn put_tab(&mut self, count: u16) {
        self.text.extend(std::iter::repeat_n('\t', count as usize));
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Hyperlink {
    data: HyperlinkData,
}

#[derive(Debug, Clone, Eq, PartialEq)]
enum HyperlinkData {
    Alacritty(AlacrittyHyperlink),
    Owned { id: Option<Arc<str>>, uri: Arc<str> },
}

#[derive(Default, Debug, Clone, Eq, PartialEq)]
pub struct Cell {
    cell: AlacrittyCell,
}

pub struct RenderableCells<'a> {
    cells: AlacrittyGridIterator<'a>,
}

#[derive(Debug, Clone)]
pub struct IndexedCell {
    pub point: Point,
    pub cell: Cell,
}

impl Deref for IndexedCell {
    type Target = Cell;

    #[inline]
    fn deref(&self) -> &Cell {
        &self.cell
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modes(u32);

impl Modes {
    pub const NONE: Self = Self(0);
    pub const APP_CURSOR: Self = Self(1 << 0);
    pub const APP_KEYPAD: Self = Self(1 << 1);
    pub const SHOW_CURSOR: Self = Self(1 << 2);
    pub const LINE_WRAP: Self = Self(1 << 3);
    pub const ORIGIN: Self = Self(1 << 4);
    pub const INSERT: Self = Self(1 << 5);
    pub const LINE_FEED_NEW_LINE: Self = Self(1 << 6);
    pub const FOCUS_IN_OUT: Self = Self(1 << 7);
    pub const ALTERNATE_SCROLL: Self = Self(1 << 8);
    pub const BRACKETED_PASTE: Self = Self(1 << 9);
    pub const SGR_MOUSE: Self = Self(1 << 10);
    pub const UTF8_MOUSE: Self = Self(1 << 11);
    pub const ALT_SCREEN: Self = Self(1 << 12);
    pub const MOUSE_REPORT_CLICK: Self = Self(1 << 13);
    pub const MOUSE_DRAG: Self = Self(1 << 14);
    pub const MOUSE_MOTION: Self = Self(1 << 15);
    pub const VI: Self = Self(1 << 16);
    pub const MOUSE_MODE: Self =
        Self(Self::MOUSE_REPORT_CLICK.0 | Self::MOUSE_DRAG.0 | Self::MOUSE_MOTION.0);

    pub const fn empty() -> Self {
        Self::NONE
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }
}

impl BitOr for Modes {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for Modes {
    fn bitor_assign(&mut self, rhs: Self) {
        self.insert(rhs);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cursor {
    pub shape: CursorShape,
    pub point: Point,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
    HollowBlock,
    Hidden,
}

impl From<SettingsCursorShape> for CursorShape {
    fn from(shape: SettingsCursorShape) -> Self {
        match shape {
            SettingsCursorShape::Block => Self::Block,
            SettingsCursorShape::Underline => Self::Underline,
            SettingsCursorShape::Bar => Self::Bar,
            SettingsCursorShape::Hollow => Self::HollowBlock,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Point {
    pub line: i32,
    pub column: usize,
}

impl Point {
    pub fn new(line: i32, column: usize) -> Self {
        Self { line, column }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Range {
    start: Point,
    end: Point,
}

impl Range {
    pub fn new(start: Point, end: Point) -> Self {
        Self { start, end }
    }

    pub fn start(&self) -> Point {
        self.start
    }

    pub fn end(&self) -> Point {
        self.end
    }

    pub fn contains(&self, point: Point) -> bool {
        self.start <= point && point <= self.end
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SelectionRange {
    pub start: Point,
    pub end: Point,
    pub is_block: bool,
}

impl SelectionRange {
    pub fn point_range(self) -> Range {
        Range::new(self.start, self.end)
    }
}

// TODO: Un-pub
#[derive(Clone)]
pub struct Content {
    pub cells: Vec<IndexedCell>,
    pub mode: Modes,
    pub total_lines: usize,
    pub display_offset: usize,
    pub columns: usize,
    pub screen_lines: usize,
    pub selection: Option<SelectionRange>,
    pub cursor: Cursor,
    pub cursor_char: char,
    pub terminal_bounds: TerminalBounds,
    pub last_hovered_word: Option<HoveredWord>,
    pub grid_lines_change: GridLinesChange,
    pub scrolled_to_top: bool,
    pub scrolled_to_bottom: bool,
    pub bottom_row_occupied: bool,
}

#[derive(Debug, Default, Clone, Eq, PartialEq)]
pub enum GridLinesChange {
    #[default]
    Unchanged,
    Changed,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct HoveredWord {
    pub word: String,
    pub word_match: Range,
    pub id: usize,
}

impl Default for Content {
    fn default() -> Self {
        Content {
            cells: Default::default(),
            mode: Default::default(),
            total_lines: Default::default(),
            display_offset: Default::default(),
            columns: Default::default(),
            screen_lines: Default::default(),
            selection: Default::default(),
            cursor: Cursor {
                shape: CursorShape::Block,
                point: Point::new(0, 0),
            },
            cursor_char: Default::default(),
            terminal_bounds: Default::default(),
            last_hovered_word: None,
            grid_lines_change: Default::default(),
            scrolled_to_top: false,
            scrolled_to_bottom: false,
            bottom_row_occupied: false,
        }
    }
}

#[derive(PartialEq, Eq)]
enum SelectionPhase {
    Selecting,
    Ended,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PressRoute {
    Application,
    Selection,
    CapturedLink,
}

#[cfg(test)]
mod domain_tests {
    use super::*;

    #[test]
    fn strip_ansi_text_removes_ansi_and_handles_carriage_returns() {
        let cases = [
            ("no escape codes here\n", "no escape codes here\n"),
            ("\x1b[31mhello\x1b[0m", "hello"),
            ("\x1b[1;32mfoo\x1b[0m bar", "foo bar"),
            ("progress 10%\rprogress 100%\n", "progress 100%\n"),
        ];

        for (input, expected) in cases {
            assert_eq!(strip_ansi_text(input.as_bytes()), expected);
        }
    }

    #[test]
    fn parse_ansi_text_records_foreground_and_background_spans() {
        let parsed = parse_ansi_text(b"\x1b[31mred\x1b[44mblue-bg\x1b[0mplain");

        assert_eq!(parsed.text, "redblue-bgplain");
        assert_eq!(
            parsed.foreground_spans,
            vec![
                (0..0, None),
                (0..10, Some(Color::Named(NamedColor::Red))),
                (10..15, None),
            ]
        );
        assert_eq!(
            parsed.background_spans,
            vec![
                (0..3, None),
                (3..10, Some(Color::Named(NamedColor::Blue))),
                (10..15, None),
            ]
        );
    }

    #[test]
    fn terminal_cell_clone_shares_extra_storage() {
        let mut cell = Cell::default();
        cell.push_zerowidth('a');

        let clone = cell.clone();

        match (&cell.cell.extra, &clone.cell.extra) {
            (Some(extra), Some(clone_extra)) => assert!(Arc::ptr_eq(extra, clone_extra)),
            _ => panic!("expected extra storage on both cells"),
        }
    }
}

actions!(
    terminal,
    [
        /// Clears the terminal screen.
        Clear,
        /// Copies selected text to the clipboard.
        Copy,
        /// Pastes from the clipboard.
        Paste,
        /// Pastes the text from the clipboard.
        PasteText,
        /// Shows the character palette for special characters.
        ShowCharacterPalette,
        /// Searches for text in the terminal.
        SearchTest,
        /// Scrolls up by one line.
        ScrollLineUp,
        /// Scrolls down by one line.
        ScrollLineDown,
        /// Scrolls up by one page.
        ScrollPageUp,
        /// Scrolls down by one page.
        ScrollPageDown,
        /// Scrolls up by half a page.
        ScrollHalfPageUp,
        /// Scrolls down by half a page.
        ScrollHalfPageDown,
        /// Scrolls to the top of the terminal buffer.
        ScrollToTop,
        /// Scrolls to the bottom of the terminal buffer.
        ScrollToBottom,
        /// Toggles vi mode in the terminal.
        ToggleViMode,
        /// Selects all text in the terminal.
        SelectAll,
    ]
);

const DEBUG_TERMINAL_WIDTH: Pixels = px(500.);
const DEBUG_TERMINAL_HEIGHT: Pixels = px(30.);
const DEBUG_CELL_WIDTH: Pixels = px(5.);
const DEBUG_LINE_HEIGHT: Pixels = px(5.);

/// Inserts Zed-specific environment variables for terminal sessions.
/// Used by both local terminals and remote terminals (via SSH).
pub fn insert_zed_terminal_env(
    env: &mut HashMap<String, String>,
    version: &impl std::fmt::Display,
) {
    env.insert("ZED_TERM".to_string(), "true".to_string());
    env.insert("TERM_PROGRAM".to_string(), "zed".to_string());
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    env.insert("TERM_PROGRAM_VERSION".to_string(), version.to_string());
}

///Upward flowing events, for changing the title and such
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    TitleChanged,
    BreadcrumbsChanged,
    OutputReplaced,
    CloseTerminal,
    Bell,
    Wakeup,
    BlinkChanged(bool),
    SelectionsChanged,
    NewNavigationTarget(Option<MaybeNavigationTarget>),
    Open(MaybeNavigationTarget),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathLikeTarget {
    /// File system path, absolute or relative, existing or not.
    /// Might have line and column number(s) attached as `file.rs:1:23`
    pub maybe_path: String,
    /// Current working directory of the terminal
    pub working_directory: Option<PathBuf>,
}

/// A string inside terminal, potentially useful as a URI that can be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaybeNavigationTarget {
    /// HTTP, git, etc. string determined by the `URL_REGEX` regex.
    Url(String),
    /// File system path, absolute or relative, existing or not.
    /// Might have line and column number(s) attached as `file.rs:1:23`
    PathLike(PathLikeTarget),
}

#[derive(Clone)]
enum InternalEvent {
    Resize(TerminalBounds),
    Clear,
    // FocusNextMatch,
    Scroll(Scroll),
    ScrollToPoint(Point),
    SetSelection(Option<Selection>),
    UpdateSelection(GpuiPoint<Pixels>),
    FindHyperlink(GpuiPoint<Pixels>, bool),
    ProcessHyperlink(HyperlinkMatch, bool),
    // Whether keep selection when copy
    Copy(Option<bool>),
    // Vi mode events
    ToggleViMode,
    ViMotion(ViMotion),
    MoveViCursorToPoint(Point),
}

type ClipboardFormatter = Arc<dyn Fn(&str) -> String + Sync + Send + 'static>;
type ColorFormatter = Arc<dyn Fn(Rgb) -> String + Sync + Send + 'static>;
type TextAreaSizeFormatter = Arc<dyn Fn(TerminalBounds) -> String + Sync + Send + 'static>;

#[derive(Clone)]
pub(crate) enum TerminalBackendEvent {
    MouseCursorDirty,
    Title(String),
    ResetTitle,
    ClipboardStore(String),
    ClipboardLoad(ClipboardFormatter),
    ColorRequest(usize, ColorFormatter),
    PtyWrite(String),
    TextAreaSizeRequest(TextAreaSizeFormatter),
    CursorBlinkingChange,
    Wakeup,
    Bell,
    Exit,
    ChildExit(ExitStatus),
}

impl fmt::Debug for TerminalBackendEvent {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::MouseCursorDirty => f.write_str("MouseCursorDirty"),
            Self::Title(title) => write!(f, "Title({title})"),
            Self::ResetTitle => f.write_str("ResetTitle"),
            Self::ClipboardStore(data) => write!(f, "ClipboardStore({data})"),
            Self::ClipboardLoad(_) => f.write_str("ClipboardLoad"),
            Self::ColorRequest(index, _) => write!(f, "ColorRequest({index})"),
            Self::PtyWrite(output) => write!(f, "PtyWrite({output})"),
            Self::TextAreaSizeRequest(_) => f.write_str("TextAreaSizeRequest"),
            Self::CursorBlinkingChange => f.write_str("CursorBlinkingChange"),
            Self::Wakeup => f.write_str("Wakeup"),
            Self::Bell => f.write_str("Bell"),
            Self::Exit => f.write_str("Exit"),
            Self::ChildExit(status) => write!(f, "ChildExit({status})"),
        }
    }
}

enum PtyEvent {
    Event(TerminalBackendEvent, u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalBounds {
    pub cell_width: Pixels,
    pub line_height: Pixels,
    pub bounds: Bounds<Pixels>,
}

impl TerminalBounds {
    pub fn new(line_height: Pixels, cell_width: Pixels, bounds: Bounds<Pixels>) -> Self {
        TerminalBounds {
            cell_width,
            line_height,
            bounds,
        }
    }

    pub fn num_lines(&self) -> usize {
        // Tolerance to prevent f32 precision from losing a row:
        // `N * line_height / line_height` can be N-epsilon, which floor()
        // would round down, pushing the first line into invisible scrollback.
        let raw = self.bounds.size.height / self.line_height;
        raw.next_up().floor() as usize
    }

    pub fn num_columns(&self) -> usize {
        let raw = self.bounds.size.width / self.cell_width;
        raw.next_up().floor() as usize
    }

    pub fn height(&self) -> Pixels {
        self.bounds.size.height
    }

    pub fn width(&self) -> Pixels {
        self.bounds.size.width
    }

    pub fn cell_width(&self) -> Pixels {
        self.cell_width
    }

    pub fn line_height(&self) -> Pixels {
        self.line_height
    }
}

impl Default for TerminalBounds {
    fn default() -> Self {
        TerminalBounds::new(
            DEBUG_LINE_HEIGHT,
            DEBUG_CELL_WIDTH,
            Bounds {
                origin: GpuiPoint::default(),
                size: Size {
                    width: DEBUG_TERMINAL_WIDTH,
                    height: DEBUG_TERMINAL_HEIGHT,
                },
            },
        )
    }
}

fn normalize_terminal_bounds(mut bounds: TerminalBounds) -> TerminalBounds {
    bounds.bounds.size.height = cmp::max(bounds.line_height, bounds.height());
    bounds.bounds.size.width = cmp::max(bounds.cell_width, bounds.width());
    bounds
}

#[derive(Error, Debug)]
pub struct TerminalError {
    pub directory: Option<PathBuf>,
    pub program: Option<String>,
    pub args: Option<Vec<String>>,
    pub title_override: Option<String>,
    pub source: std::io::Error,
}

impl TerminalError {
    fn fmt_directory(&self) -> String {
        self.directory
            .clone()
            .map(|path| {
                match path
                    .into_os_string()
                    .into_string()
                    .map_err(|os_str| format!("<non-utf8 path> {}", os_str.to_string_lossy()))
                {
                    Ok(s) => s,
                    Err(s) => s,
                }
            })
            .unwrap_or_else(|| "<none specified>".to_string())
    }

    fn fmt_shell(&self) -> String {
        if let Some(title_override) = &self.title_override {
            format!(
                "{} {} ({})",
                self.program.as_deref().unwrap_or("<system defined shell>"),
                self.args.as_ref().into_iter().flatten().format(" "),
                title_override
            )
        } else {
            format!(
                "{} {}",
                self.program.as_deref().unwrap_or("<system defined shell>"),
                self.args.as_ref().into_iter().flatten().format(" ")
            )
        }
    }
}

impl Display for TerminalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dir_string: String = self.fmt_directory();
        let shell = self.fmt_shell();

        write!(
            f,
            "Working directory: {} Shell command: `{}`, IOError: {}",
            dir_string, shell, self.source
        )
    }
}

// https://github.com/alacritty/alacritty/blob/cb3a79dbf6472740daca8440d5166c1d4af5029e/extra/man/alacritty.5.scd?plain=1#L207-L213
const DEFAULT_SCROLL_HISTORY_LINES: usize = 10_000;
pub const MAX_SCROLL_HISTORY_LINES: usize = 100_000;
static NEXT_INIT_COMMAND_STARTUP_MARKER_ID: AtomicU64 = AtomicU64::new(1);

const INIT_COMMAND_STARTUP_MARKER_PREFIX: &str = "__zed_init_command_ready_";
const INIT_COMMAND_STARTUP_MARKER_SUFFIX: &str = "__";
const INIT_COMMAND_STARTUP_MARKER_SEARCH_LINES: usize = 64;

fn init_command_startup_marker(marker_id: u64) -> String {
    format!("{INIT_COMMAND_STARTUP_MARKER_PREFIX}{marker_id}{INIT_COMMAND_STARTUP_MARKER_SUFFIX}")
}

fn init_command_startup_marker_command(shell_kind: ShellKind, marker_id: u64) -> String {
    // Split the marker across the command so its echo can't satisfy the
    // handshake; only the command's output contains the contiguous marker.
    match shell_kind {
        ShellKind::PowerShell | ShellKind::Pwsh => format!(
            "Write-Output ('{INIT_COMMAND_STARTUP_MARKER_PREFIX}' + '{marker_id}' + '{INIT_COMMAND_STARTUP_MARKER_SUFFIX}')"
        ),
        ShellKind::Cmd => {
            format!(
                "<nul set /p zed_init_ready={INIT_COMMAND_STARTUP_MARKER_PREFIX}&echo {marker_id}{INIT_COMMAND_STARTUP_MARKER_SUFFIX}"
            )
        }
        ShellKind::Nushell => {
            format!(
                "print $\"{INIT_COMMAND_STARTUP_MARKER_PREFIX}({marker_id}){INIT_COMMAND_STARTUP_MARKER_SUFFIX}\""
            )
        }
        ShellKind::Posix
        | ShellKind::Csh
        | ShellKind::Tcsh
        | ShellKind::Rc
        | ShellKind::Fish
        | ShellKind::Xonsh
        | ShellKind::Elvish => format!(
            "printf '%s%s%s\\n' {INIT_COMMAND_STARTUP_MARKER_PREFIX} {marker_id} {INIT_COMMAND_STARTUP_MARKER_SUFFIX}"
        ),
    }
}

pub struct TerminalMode(TerminalModeKind);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MouseInputMode {
    ReportToTerminal,
    LocalSelection,
}

enum TerminalModeKind {
    Interactive,
    InteractiveWithCompletion(Sender<Option<ExitStatus>>),
}

impl TerminalMode {
    /// Creates a terminal for an interactive shell.
    pub fn interactive() -> Self {
        Self(TerminalModeKind::Interactive)
    }

    /// Creates an interactive terminal that reports when its shell exits.
    pub fn interactive_with_completion(completion_tx: Sender<Option<ExitStatus>>) -> Self {
        Self(TerminalModeKind::InteractiveWithCompletion(completion_tx))
    }
}

pub struct TerminalBuilder {
    terminal: Terminal,
    events_rx: UnboundedReceiver<PtyEvent>,
}

impl TerminalBuilder {
    pub fn new_display_only(
        cursor_shape: SettingsCursorShape,
        alternate_scroll: AlternateScroll,
        max_scroll_history_lines: Option<usize>,
        window_id: u64,
        background_executor: &BackgroundExecutor,
        path_style: PathStyle,
    ) -> TerminalBuilder {
        Self::new_display_only_with_bounds(
            cursor_shape,
            alternate_scroll,
            max_scroll_history_lines,
            window_id,
            background_executor,
            path_style,
            TerminalBounds::default(),
        )
    }

    pub fn new_display_only_with_bounds(
        cursor_shape: SettingsCursorShape,
        alternate_scroll: AlternateScroll,
        max_scroll_history_lines: Option<usize>,
        window_id: u64,
        background_executor: &BackgroundExecutor,
        path_style: PathStyle,
        terminal_bounds: TerminalBounds,
    ) -> TerminalBuilder {
        let terminal_bounds = normalize_terminal_bounds(terminal_bounds);

        let scrolling_history = max_scroll_history_lines
            .unwrap_or(DEFAULT_SCROLL_HISTORY_LINES)
            .min(MAX_SCROLL_HISTORY_LINES);
        let config = display_only_term_config(scrolling_history, cursor_shape);

        let (events_tx, events_rx) = unbounded();
        let term = new_term(
            &config,
            terminal_bounds,
            events_tx.clone(),
            alternate_scroll,
            0,
        );

        let terminal = Terminal {
            terminal_type: TerminalType::DisplayOnly,
            subprocess: None,
            completion_tx: None,
            term,
            term_config: config,
            output_processor: None,
            output_events_tx: Some(events_tx),
            output_generation: 0,
            title_override: None,
            events: VecDeque::with_capacity(10),
            last_content: Content {
                terminal_bounds,
                ..Default::default()
            },
            last_mouse: None,
            mouse_down_position: None,
            matches: Vec::new(),

            selection_head: None,
            breadcrumb_text: String::new(),
            scroll_px: px(0.),
            next_link_id: 0,
            selection_phase: SelectionPhase::Ended,
            pressed_buttons: HashMap::default(),
            drag_selection: None,
            hyperlink_regex_searches: RegexSearches::default(),
            vi_mode_enabled: false,
            is_remote_terminal: false,
            last_mouse_move_time: Instant::now(),
            last_hyperlink_search_position: None,
            mouse_down_hyperlink: None,
            #[cfg(windows)]
            shell_program: None,
            activation_script: Vec::new(),
            template: CopyTemplate {
                shell: Shell::System,
                env: HashMap::default(),
                cursor_shape,
                alternate_scroll,
                max_scroll_history_lines,
                path_hyperlink_regexes: Vec::default(),
                path_hyperlink_timeout: Duration::ZERO,
                window_id,
            },
            child_exited: None,
            keyboard_input_sent: false,
            init_command_startup_marker: None,
            init_command_startup_tx: None,
            event_loop_task: Task::ready(Ok(())),
            background_executor: background_executor.clone(),
            path_style,
            cwd_history: Vec::new(),
            pending_cwd_boundary: None,
            cwd_history_total_lines: None,
            #[cfg(any(test, feature = "test-support"))]
            input_log: Vec::new(),
            #[cfg(test)]
            suppress_hyperlink_throttle_once: false,
            #[cfg(any(test, feature = "test-support"))]
            pty_write_log: Default::default(),
        };

        TerminalBuilder {
            terminal,
            events_rx,
        }
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub fn new(
        working_directory: Option<PathBuf>,
        mode: TerminalMode,
        shell: Shell,
        mut env: HashMap<String, String>,
        cursor_shape: SettingsCursorShape,
        alternate_scroll: AlternateScroll,
        max_scroll_history_lines: Option<usize>,
        path_hyperlink_regexes: Vec<String>,
        path_hyperlink_timeout: Duration,
        is_remote_terminal: bool,
        window_id: u64,
        cx: &App,
        activation_script: Vec<String>,
        path_style: PathStyle,
    ) -> Task<Result<TerminalBuilder>> {
        let version = release_channel::AppVersion::global(cx);
        let background_executor = cx.background_executor().clone();
        // Headless hosts (e.g. the eval CLI) have no controlling TTY, so PTY
        // allocation / acquiring a controlling terminal fails with `ENOTTY`.
        // When set, run the command as a plain subprocess instead.
        let no_pty = HeadlessTerminal::is_enabled(cx);
        #[cfg(not(windows))]
        let child_signal_mask = match current_child_signal_mask()
            .context("failed to capture terminal child signal mask")
        {
            Ok(signal_mask) => Some(signal_mask),
            Err(error) => return Task::ready(Err(error)),
        };
        let fut = futures::future::lazy(move |_| {
            let completion_tx = match mode.0 {
                TerminalModeKind::Interactive => None,
                TerminalModeKind::InteractiveWithCompletion(completion_tx) => Some(completion_tx),
            };

            // Remove SHLVL so the spawned shell initializes it to 1, matching
            // the behavior of standalone terminal emulators like iTerm2/Kitty/Alacritty.
            for variable in util::shell_env::VARIABLES_SET_BY_EACH_SHELL {
                env.remove(variable);
            }

            // If the parent environment doesn't have a locale set
            // (As is the case when launched from a .app on MacOS),
            // and the Project doesn't have a locale set, then
            // set a fallback for our child environment to use.
            if std::env::var("LANG").is_err() {
                env.entry("LANG".to_string())
                    .or_insert_with(|| "en_US.UTF-8".to_string());
            }

            insert_zed_terminal_env(&mut env, &version);

            #[derive(Default)]
            struct ShellParams {
                program: String,
                args: Option<Vec<String>>,
                title_override: Option<String>,
            }

            impl ShellParams {
                fn new(
                    program: String,
                    args: Option<Vec<String>>,
                    title_override: Option<String>,
                ) -> Self {
                    log::debug!("Using {program} as shell");
                    Self {
                        program,
                        args,
                        title_override,
                    }
                }
            }

            let shell_params = match shell.clone() {
                Shell::System => {
                    if cfg!(windows) {
                        Some(ShellParams::new(
                            util::shell::get_windows_system_shell(),
                            None,
                            None,
                        ))
                    } else {
                        None
                    }
                }
                Shell::Program(program) => Some(ShellParams::new(program, None, None)),
                Shell::WithArguments {
                    program,
                    args,
                    title_override,
                } => Some(ShellParams::new(program, Some(args), title_override)),
            };
            let terminal_title_override =
                shell_params.as_ref().and_then(|e| e.title_override.clone());

            #[cfg(windows)]
            let shell_program = shell_params.as_ref().map(|params| {
                use util::ResultExt;

                Self::resolve_path(&params.program)
                    .log_err()
                    .unwrap_or(params.program.clone())
            });

            // Note: when remoting, this shell_kind will scrutinize `ssh` or
            // `wsl.exe` as a shell and fall back to posix or powershell based on
            // the compilation target. This is fine right now due to the restricted
            // way we use the return value, but would become incorrect if we
            // supported remoting into windows.
            let shell_kind = shell.shell_kind(cfg!(windows));

            let scrolling_history = max_scroll_history_lines
                .unwrap_or(DEFAULT_SCROLL_HISTORY_LINES)
                .min(MAX_SCROLL_HISTORY_LINES);
            let config = pty_term_config(scrolling_history, cursor_shape);

            //Spawn a task so the Alacritty EventLoop (or the subprocess reader) can communicate with us
            //TODO: Remove with a bounded sender which can be dispatched on &self
            let (events_tx, events_rx) = unbounded();
            //Set up the terminal...
            let term = new_term(
                &config,
                TerminalBounds::default(),
                events_tx.clone(),
                alternate_scroll,
                0,
            );

            // When `no_pty` is set (headless hosts), run the command as a plain
            // subprocess and pump its piped output into the same emulator the
            // PTY path would feed.
            let (terminal_type, subprocess) = if no_pty {
                let (program, args) = match &shell_params {
                    Some(params) => (
                        params.program.clone(),
                        params.args.clone().unwrap_or_default(),
                    ),
                    None => (util::shell::get_system_shell(), Vec::new()),
                };
                let subprocess = match spawn_subprocess(
                    program,
                    args,
                    env.clone(),
                    working_directory.clone(),
                    term.clone(),
                    events_tx,
                    &background_executor,
                ) {
                    Ok(subprocess) => subprocess,
                    Err(error) => {
                        bail!(TerminalError {
                            directory: working_directory,
                            program: shell_params.as_ref().map(|params| params.program.clone()),
                            args: shell_params.as_ref().and_then(|params| params.args.clone()),
                            title_override: terminal_title_override,
                            source: std::io::Error::other(format!("{error:#}")),
                        });
                    }
                };
                (TerminalType::DisplayOnly, Some(subprocess))
            } else {
                let alacritty_shell = shell_params.as_ref().map(|params| {
                    (
                        params.program.clone(),
                        params.args.clone().unwrap_or_default(),
                    )
                });
                let pty_options = pty_options(
                    alacritty_shell,
                    working_directory.clone(),
                    env.clone(),
                    // We pass in the foreground thread's signal mask to the child process via pty_options,
                    // so terminal construction can run on a background thread without breaking Ctrl-C and other signals
                    // otherwise the terminal would inherit the background executor's signal mask which blocks
                    // some terminal signals
                    #[cfg(not(windows))]
                    child_signal_mask,
                    #[cfg(windows)]
                    shell_kind.tty_escape_args(),
                );

                //Setup the pty...
                let pty = match open_pty(&pty_options, TerminalBounds::default(), window_id) {
                    Ok(pty) => pty,
                    Err(error) => {
                        bail!(TerminalError {
                            directory: working_directory,
                            program: shell_params.as_ref().map(|params| params.program.clone()),
                            args: shell_params.as_ref().and_then(|params| params.args.clone()),
                            title_override: terminal_title_override,
                            source: error,
                        });
                    }
                };

                let pid_getter = ProcessIdGetter::from(&pty);

                //And connect them together
                let pty_tx =
                    spawn_event_loop(term.clone(), events_tx, pty, pty_options.drain_on_exit)?;

                (
                    TerminalType::Pty {
                        resources: PtyResources::Active(pty_tx),
                        info: Arc::new(PtyProcessInfo::new(pid_getter)),
                    },
                    None,
                )
            };

            let terminal = Terminal {
                terminal_type,
                subprocess,
                completion_tx,
                term,
                term_config: config,
                output_processor: None,
                output_events_tx: None,
                output_generation: 0,
                title_override: terminal_title_override,
                events: VecDeque::with_capacity(10), //Should never get this high.
                last_content: Default::default(),
                last_mouse: None,
                mouse_down_position: None,
                matches: Vec::new(),

                selection_head: None,
                breadcrumb_text: String::new(),
                scroll_px: px(0.),
                next_link_id: 0,
                selection_phase: SelectionPhase::Ended,
                pressed_buttons: HashMap::default(),
                drag_selection: None,
                hyperlink_regex_searches: RegexSearches::new(
                    &path_hyperlink_regexes,
                    path_hyperlink_timeout,
                ),
                vi_mode_enabled: false,
                is_remote_terminal,
                last_mouse_move_time: Instant::now(),
                last_hyperlink_search_position: None,
                mouse_down_hyperlink: None,
                #[cfg(windows)]
                shell_program,
                activation_script: activation_script.clone(),
                template: CopyTemplate {
                    shell,
                    env,
                    cursor_shape,
                    alternate_scroll,
                    max_scroll_history_lines,
                    path_hyperlink_regexes,
                    path_hyperlink_timeout,
                    window_id,
                },
                child_exited: None,
                keyboard_input_sent: false,
                init_command_startup_marker: None,
                init_command_startup_tx: None,
                event_loop_task: Task::ready(Ok(())),
                background_executor,
                path_style,
                cwd_history: if is_remote_terminal {
                    Vec::new()
                } else {
                    working_directory
                        .as_ref()
                        .map(|working_directory| {
                            vec![CwdHistoryEntry {
                                scrollback_position: i32::MIN,
                                working_directory: working_directory.clone(),
                            }]
                        })
                        .unwrap_or_default()
                },
                pending_cwd_boundary: None,
                cwd_history_total_lines: None,
                #[cfg(any(test, feature = "test-support"))]
                input_log: Vec::new(),
                #[cfg(test)]
                suppress_hyperlink_throttle_once: false,
                #[cfg(any(test, feature = "test-support"))]
                pty_write_log: Default::default(),
            };

            if !activation_script.is_empty() {
                for activation_script in activation_script {
                    terminal.write_to_pty(activation_script.into_bytes());
                    // Simulate enter key press
                    // NOTE(PowerShell): using `\r\n` will put PowerShell in a continuation mode (infamous >> character)
                    // and generally mess up the rendering.
                    terminal.write_to_pty(b"\x0d");
                }
                // In order to clear the screen at this point, we have two options:
                // 1. We can send a shell-specific command such as "clear" or "cls"
                // 2. We can "echo" a marker message that we will then catch when handling a Wakeup event
                //    and clear the screen using `terminal.clear()` method
                // We cannot issue a `terminal.clear()` command at this point as alacritty is evented
                // and while we have sent the activation script to the pty, it will be executed asynchronously.
                // Therefore, we somehow need to wait for the activation script to finish executing before we
                // can proceed with clearing the screen.
                terminal.write_to_pty(shell_kind.clear_screen_command().as_bytes());
                // Simulate enter key press
                terminal.write_to_pty(b"\x0d");
            }

            Ok(TerminalBuilder {
                terminal,
                events_rx,
            })
        });
        cx.background_spawn(fut)
    }

    pub fn subscribe(mut self, cx: &Context<Terminal>) -> Terminal {
        //Event loop
        self.terminal.event_loop_task = cx.spawn(async move |terminal, cx| {
            while let Some(event) = self.events_rx.next().await {
                terminal.update(cx, |terminal, cx| {
                    //Process the first event immediately for lowered latency
                    terminal.process_pty_event(event, cx);
                })?;

                'outer: loop {
                    let mut events = Vec::new();

                    #[cfg(any(test, feature = "test-support"))]
                    let mut timer = cx.background_executor().simulate_random_delay().fuse();
                    #[cfg(not(any(test, feature = "test-support")))]
                    let mut timer = cx
                        .background_executor()
                        .timer(std::time::Duration::from_millis(4))
                        .fuse();

                    let mut wakeup = None;
                    loop {
                        futures::select_biased! {
                            _ = timer => break,
                            event = self.events_rx.next() => {
                                if let Some(event) = event {
                                    match event {
                                        PtyEvent::Event(TerminalBackendEvent::Wakeup, generation) => {
                                            wakeup = Some(generation);
                                        }
                                        event => events.push(event),
                                    }

                                    if events.len() > 100 {
                                        break;
                                    }
                                } else {
                                    break;
                                }
                            },
                        }
                    }

                    if events.is_empty() && wakeup.is_none() {
                        yield_now().await;
                        break 'outer;
                    }

                    terminal.update(cx, |this, cx| {
                        if let Some(generation) = wakeup {
                            this.process_pty_event(
                                PtyEvent::Event(TerminalBackendEvent::Wakeup, generation),
                                cx,
                            );
                        }

                        for event in events {
                            this.process_pty_event(event, cx);
                        }
                    })?;
                    yield_now().await;
                }
            }
            anyhow::Ok(())
        });
        self.terminal
    }

    #[cfg(windows)]
    fn resolve_path(path: &str) -> Result<String> {
        use windows::Win32::Storage::FileSystem::SearchPathW;
        use windows::core::HSTRING;

        let path = if path.starts_with(r"\\?\") || !path.contains(&['/', '\\']) {
            path.to_string()
        } else {
            r"\\?\".to_string() + path
        };

        let required_length = unsafe { SearchPathW(None, &HSTRING::from(&path), None, None, None) };
        let mut buf = vec![0u16; required_length as usize];
        let size = unsafe { SearchPathW(None, &HSTRING::from(&path), None, Some(&mut buf), None) };

        Ok(String::from_utf16(&buf[..size as usize])?)
    }
}

/// Separates retained PTY process metadata from resources needed only while
/// the terminal is live.
enum PtyResources {
    Active(PtySender),
    Released,
}

enum TerminalType {
    Pty {
        resources: PtyResources,
        info: Arc<PtyProcessInfo>,
    },
    DisplayOnly,
}

pub struct Terminal {
    terminal_type: TerminalType,
    /// Set for non-PTY terminals (see [`HeadlessTerminal`]); owns the spawned
    /// subprocess and the task pumping its output into the grid.
    subprocess: Option<SubprocessHandle>,
    completion_tx: Option<Sender<Option<ExitStatus>>>,
    term: Arc<AlacrittyTermLock>,
    term_config: AlacrittyTermConfig,
    output_processor: Option<Processor<StdSyncHandler>>,
    output_events_tx: Option<futures::channel::mpsc::UnboundedSender<PtyEvent>>,
    output_generation: u64,
    events: VecDeque<InternalEvent>,
    /// This is only used for mouse mode cell change detection
    last_mouse: Option<(Point, SelectionSide)>,
    /// Window-relative position of the most recent left mouse-down. Used to
    /// apply a drag threshold before starting a selection (see #58970).
    mouse_down_position: Option<GpuiPoint<Pixels>>,
    pub matches: Vec<Range>,
    pub last_content: Content,
    pub selection_head: Option<Point>,

    pub breadcrumb_text: String,
    title_override: Option<String>,
    scroll_px: Pixels,
    next_link_id: usize,
    selection_phase: SelectionPhase,
    pressed_buttons: HashMap<MouseButton, PressRoute>,
    drag_selection: Option<alacritty::SelectionSnapshot>,
    hyperlink_regex_searches: RegexSearches,
    vi_mode_enabled: bool,
    is_remote_terminal: bool,
    last_mouse_move_time: Instant,
    last_hyperlink_search_position: Option<GpuiPoint<Pixels>>,
    mouse_down_hyperlink: Option<HyperlinkMatch>,
    #[cfg(windows)]
    shell_program: Option<String>,
    template: CopyTemplate,
    activation_script: Vec<String>,
    child_exited: Option<ExitStatus>,
    keyboard_input_sent: bool,
    init_command_startup_marker: Option<String>,
    init_command_startup_tx: Option<Sender<()>>,
    event_loop_task: Task<Result<(), anyhow::Error>>,
    background_executor: BackgroundExecutor,
    path_style: PathStyle,
    cwd_history: Vec<CwdHistoryEntry>,
    pending_cwd_boundary: Option<i32>,
    /// Lines on the main screen and in its scrollback when it was last drawn. Fewer lines than
    /// that mean that a program cleared the scrollback, which moves every line of `cwd_history`.
    cwd_history_total_lines: Option<usize>,
    #[cfg(any(test, feature = "test-support"))]
    input_log: Vec<Vec<u8>>,
    #[cfg(test)]
    suppress_hyperlink_throttle_once: bool,
    #[cfg(any(test, feature = "test-support"))]
    pty_write_log: std::cell::RefCell<Vec<Vec<u8>>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CwdHistoryEntry {
    /// Line offset in the retained scrollback buffer.
    scrollback_position: i32,
    working_directory: PathBuf,
}

struct CopyTemplate {
    shell: Shell,
    env: HashMap<String, String>,
    cursor_shape: SettingsCursorShape,
    alternate_scroll: AlternateScroll,
    max_scroll_history_lines: Option<usize>,
    path_hyperlink_regexes: Vec<String>,
    path_hyperlink_timeout: Duration,
    window_id: u64,
}

const FIND_HYPERLINK_THROTTLE_PX: Pixels = px(5.0);
const FIND_HYPERLINK_THROTTLE: Duration = Duration::from_millis(100);

/// Minimum pointer movement before a left click begins a selection. This keeps
/// a click that jitters by a pixel or two (such as the window-focusing click)
/// from starting a selection and, with `copy_on_select` enabled, clobbering the
/// clipboard. Mirrors the drag threshold used by gpui's `div` element.
const SELECTION_DRAG_THRESHOLD: f64 = 2.0;

impl Terminal {
    fn process_pty_event(&mut self, event: PtyEvent, cx: &mut Context<Self>) {
        match event {
            PtyEvent::Event(event, generation) => {
                if self.output_events_tx.is_none() || generation == self.output_generation {
                    self.process_event(event, cx);
                }
            }
        }
    }

    fn process_event(&mut self, event: TerminalBackendEvent, cx: &mut Context<Self>) {
        match event {
            TerminalBackendEvent::Title(title) => {
                // ignore default shell program title change as windows always sends those events
                // and it would end up showing the shell executable path in breadcrumbs
                #[cfg(windows)]
                if self
                    .shell_program
                    .as_ref()
                    .map(|e| *e == title)
                    .unwrap_or(false)
                {
                    return;
                }

                if title == self.breadcrumb_text {
                    return;
                }

                // An agent CLI's tab shows the session name it puts in the title. Agents animate
                // a spinner before that name many times a second, which leaves the tab as it is.
                let session_title_changed =
                    agent_session_title(&self.breadcrumb_text) != agent_session_title(&title);
                self.breadcrumb_text = title;
                cx.emit(Event::BreadcrumbsChanged);
                if session_title_changed {
                    cx.emit(Event::TitleChanged);
                }
            }
            TerminalBackendEvent::ResetTitle => {
                if self.breadcrumb_text.is_empty() {
                    return;
                }
                let session_title_changed = agent_session_title(&self.breadcrumb_text).is_some();
                self.breadcrumb_text = String::new();
                cx.emit(Event::BreadcrumbsChanged);
                if session_title_changed {
                    cx.emit(Event::TitleChanged);
                }
            }
            TerminalBackendEvent::ClipboardStore(data) => {
                cx.write_to_clipboard(ClipboardItem::new_string(data))
            }
            TerminalBackendEvent::ClipboardLoad(format) => {
                self.write_to_pty(
                    match &cx.read_from_clipboard().and_then(|item| item.text()) {
                        // The terminal only supports pasting strings, not images.
                        Some(text) => format(text),
                        _ => format(""),
                    }
                    .into_bytes(),
                )
            }
            TerminalBackendEvent::PtyWrite(out) => self.write_to_pty(out.into_bytes()),
            TerminalBackendEvent::TextAreaSizeRequest(format) => {
                self.write_to_pty(format(self.last_content.terminal_bounds).into_bytes())
            }
            TerminalBackendEvent::CursorBlinkingChange => {
                let terminal = self.term.lock();
                let blinking = terminal.cursor_style().blinking;
                cx.emit(Event::BlinkChanged(blinking));
            }
            TerminalBackendEvent::Bell => {
                cx.emit(Event::Bell);
            }
            TerminalBackendEvent::Exit => self.register_process_exit(None, cx),
            TerminalBackendEvent::MouseCursorDirty => {
                //NOOP, Handled in render
            }
            TerminalBackendEvent::Wakeup => {
                self.detect_init_command_startup_marker();
                cx.emit(Event::Wakeup);

                if let TerminalType::Pty { info, .. } = &self.terminal_type {
                    info.emit_title_changed_if_changed(cx);
                }
            }
            TerminalBackendEvent::ColorRequest(index, format) => {
                // It's important that the color request is processed here to retain relative order
                // with other PTY writes. Otherwise applications might witness out-of-order
                // responses to requests. For example: An application sending `OSC 11 ; ? ST`
                // (color request) followed by `CSI c` (request device attributes) would receive
                // the response to `CSI c` first.
                // Instead of locking, we could store the colors in `self.last_content`. But then
                // we might respond with out of date value if a "set color" sequence is immediately
                // followed by a color request sequence.

                let color = self.term.lock().colors()[index]
                    .unwrap_or_else(|| to_vte_rgb(get_color_at_index(index, cx.theme().as_ref())));
                self.write_to_pty(format(color).into_bytes());
            }
            TerminalBackendEvent::ChildExit(exit_status) => {
                self.register_process_exit(Some(exit_status), cx);
            }
        }
    }

    pub fn is_selecting_with_mouse(&self) -> bool {
        self.pressed_buttons.get(&MouseButton::Left) == Some(&PressRoute::Selection)
    }

    pub fn is_mouse_button_pressed(&self, button: MouseButton) -> bool {
        self.pressed_buttons.contains_key(&button)
    }

    fn process_terminal_event(
        &mut self,
        event: &InternalEvent,
        term: &mut AlacrittyTerm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            &InternalEvent::Resize(new_bounds) => {
                let new_bounds = normalize_terminal_bounds(new_bounds);
                trace!("Resizing: new_bounds={new_bounds:?}");

                let columns_changed =
                    self.last_content.terminal_bounds.num_columns() != new_bounds.num_columns();
                self.last_content.terminal_bounds = new_bounds;

                if let TerminalType::Pty {
                    resources: PtyResources::Active(pty_tx),
                    ..
                } = &self.terminal_type
                {
                    pty_tx.resize(new_bounds);
                }

                resize(term, new_bounds);
                self.cwd_history_total_lines = None;
                if columns_changed {
                    self.reset_cwd_history();
                }
                // If there are matches we need to emit a wake up event to
                // invalidate the matches and recalculate their locations
                // in the new terminal layout
                if !self.matches.is_empty() {
                    cx.emit(Event::Wakeup);
                }
            }
            InternalEvent::Clear => {
                trace!("Clearing");
                clear_saved_screen(term);
                self.reset_cwd_history();
                cx.emit(Event::Wakeup);
            }
            InternalEvent::Scroll(scroll) => {
                trace!("Scrolling: scroll={scroll:?}");
                scroll_display(term, *scroll);
                self.refresh_hovered_word(window, cx);

                if self.vi_mode_enabled {
                    update_vi_cursor_for_scroll(term, *scroll);
                    if let Some(selection_head) = update_selection_to_vi_cursor(term) {
                        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                        if let Some(selection_text) = selection_text(term) {
                            cx.write_to_primary(ClipboardItem::new_string(selection_text));
                        }

                        self.selection_head = Some(selection_head);
                        cx.emit(Event::SelectionsChanged)
                    }
                }
            }
            InternalEvent::SetSelection(selection) => {
                trace!("Setting selection: selection={selection:?}");
                set_term_selection(term, selection.as_ref());

                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if let Some(selection_text) = selection_text(term) {
                    cx.write_to_primary(ClipboardItem::new_string(selection_text));
                }

                if let Some(selection) = selection {
                    self.selection_head = Some(selection.head);
                }
                cx.emit(Event::SelectionsChanged)
            }
            InternalEvent::UpdateSelection(position) => {
                trace!("Updating selection: position={position:?}");
                let (point, side) = grid_point_and_side(
                    *position,
                    self.last_content.terminal_bounds,
                    display_offset(term),
                );

                if update_term_selection(term, point, side) {
                    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                    if let Some(selection_text) = selection_text(term) {
                        cx.write_to_primary(ClipboardItem::new_string(selection_text));
                    }

                    self.selection_head = Some(point);
                    cx.emit(Event::SelectionsChanged)
                }
            }

            InternalEvent::Copy(keep_selection) => {
                trace!("Copying selection: keep_selection={keep_selection:?}");
                if let Some(txt) = selection_text(term).filter(|text| !text.is_empty()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(txt));
                    if !keep_selection.unwrap_or_else(|| {
                        let settings = TerminalSettings::get_global(cx);
                        settings.keep_selection_on_copy
                    }) {
                        self.events.push_back(InternalEvent::SetSelection(None));
                    }
                }
            }
            InternalEvent::ScrollToPoint(point) => {
                trace!("Scrolling to point: point={point:?}");
                scroll_to_point(term, *point);
                self.refresh_hovered_word(window, cx);
            }
            InternalEvent::MoveViCursorToPoint(point) => {
                trace!("Move vi cursor to point: point={point:?}");
                vi_goto_point(term, *point);
                self.refresh_hovered_word(window, cx);
            }
            InternalEvent::ToggleViMode => {
                trace!("Toggling vi mode");
                self.vi_mode_enabled = !self.vi_mode_enabled;
                toggle_term_vi_mode(term);
            }
            InternalEvent::ViMotion(motion) => {
                trace!("Performing vi motion: motion={motion:?}");
                vi_motion(term, *motion);
            }
            InternalEvent::FindHyperlink(position, open) => {
                trace!("Finding hyperlink at position: position={position:?}, open={open:?}");

                let point = grid_point(
                    *position,
                    self.last_content.terminal_bounds,
                    display_offset(term),
                );

                match find_from_terminal_point(
                    term,
                    point,
                    &mut self.hyperlink_regex_searches,
                    self.path_style,
                ) {
                    Some(hyperlink) => {
                        let working_directory = self.working_directory_of_link(&hyperlink, term);
                        self.process_hyperlink(hyperlink, *open, working_directory, cx);
                    }
                    None => {
                        self.clear_hyperlink(cx);
                    }
                }
            }
            InternalEvent::ProcessHyperlink(hyperlink, open) => {
                let working_directory = self.working_directory_of_link(hyperlink, term);
                self.process_hyperlink(hyperlink.clone(), *open, working_directory, cx);
            }
        }
    }

    fn working_directory_of_link(
        &self,
        hyperlink: &HyperlinkMatch,
        term: &AlacrittyTerm,
    ) -> Option<PathBuf> {
        // `cwd_history` describes the scrollback, which the alternate screen isn't part of.
        if is_alternate_screen(term) {
            self.working_directory()
        } else {
            self.cwd_at_line(hyperlink.range.start().line, term.history_size())
        }
    }

    fn process_hyperlink(
        &mut self,
        hyperlink: HyperlinkMatch,
        open: bool,
        working_directory: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let HyperlinkMatch {
            text: maybe_url_or_path,
            is_url,
            range,
        } = hyperlink;
        let prev_hovered_word = self.last_content.last_hovered_word.take();

        let target = if is_url {
            if let Some(path) = file_links::path_of(&maybe_url_or_path) {
                let decoded_path = urlencoding::decode(path)
                    .map(|decoded| decoded.into_owned())
                    .unwrap_or(path.to_owned());

                MaybeNavigationTarget::PathLike(PathLikeTarget {
                    maybe_path: decoded_path,
                    working_directory,
                })
            } else {
                MaybeNavigationTarget::Url(maybe_url_or_path.clone())
            }
        } else {
            MaybeNavigationTarget::PathLike(PathLikeTarget {
                maybe_path: maybe_url_or_path.clone(),
                working_directory,
            })
        };

        if open {
            cx.emit(Event::Open(target));
        } else {
            self.update_selected_word(prev_hovered_word, range, maybe_url_or_path, target, cx);
        }
    }

    fn clear_hyperlink(&mut self, cx: &mut Context<Self>) {
        if self.last_content.last_hovered_word.take().is_some() {
            cx.emit(Event::NewNavigationTarget(None));
        }
    }

    fn find_hyperlink_at_point(&mut self, point: Point) -> Option<HyperlinkMatch> {
        let term_lock = self.term.lock();
        find_from_terminal_point(
            &term_lock,
            point,
            &mut self.hyperlink_regex_searches,
            self.path_style,
        )
    }

    pub fn link_at_position(&mut self, position: GpuiPoint<Pixels>) -> Option<String> {
        let bounds = self.last_content.terminal_bounds.bounds;
        if !bounds.contains(&position) {
            return None;
        }

        let point = grid_point(
            position - bounds.origin,
            self.last_content.terminal_bounds,
            self.last_content.display_offset,
        );
        let has_osc8_hyperlink = self
            .last_content
            .cells
            .iter()
            .find(|cell| cell.point == point)
            .is_some_and(|cell| cell.hyperlink().is_some());
        let hyperlink = self.find_hyperlink_at_point(point)?;
        if hyperlink.is_url || has_osc8_hyperlink {
            Some(hyperlink.text)
        } else {
            None
        }
    }

    fn update_selected_word(
        &mut self,
        prev_word: Option<HoveredWord>,
        word_match: Range,
        word: String,
        navigation_target: MaybeNavigationTarget,
        cx: &mut Context<Self>,
    ) {
        if let Some(prev_word) = prev_word
            && prev_word.word == word
            && prev_word.word_match == word_match
        {
            self.last_content.last_hovered_word = Some(prev_word);
            return;
        }

        self.last_content.last_hovered_word = Some(HoveredWord {
            word,
            word_match,
            id: self.next_link_id(),
        });
        cx.emit(Event::NewNavigationTarget(Some(navigation_target)));
        cx.notify()
    }

    fn next_link_id(&mut self) -> usize {
        let res = self.next_link_id;
        self.next_link_id = self.next_link_id.wrapping_add(1);
        res
    }

    pub fn last_content(&self) -> &Content {
        &self.last_content
    }

    pub fn set_cursor_shape(&mut self, cursor_shape: SettingsCursorShape) {
        set_default_cursor_style(&mut self.term_config, cursor_shape);
        apply_config(&self.term, &self.term_config);
    }

    /// Normalizes line endings so text captured outside a PTY starts each line at column zero.
    pub fn write_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let mut previous_byte_was_cr = false;
        let converted = convert_lf_to_crlf(bytes, &mut previous_byte_was_cr);
        self.write_raw_output(&converted, cx);
    }

    /// Terminal byte streams already contain their control sequences and must not be normalized.
    pub fn write_raw_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let mut term = self.term.lock();
        self.output_processor
            .get_or_insert_with(Processor::<StdSyncHandler>::new)
            .advance(&mut *term, bytes);
        drop(term);
        self.detect_init_command_startup_marker();
        cx.emit(Event::Wakeup);
    }

    /// Replaces all display-only output while retaining the terminal entity and its dimensions.
    pub fn replace_display_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) -> Result<()> {
        if !matches!(self.terminal_type, TerminalType::DisplayOnly) || self.subprocess.is_some() {
            bail!("cannot replace output of a process-backed terminal");
        }
        let Some(events_tx) = &self.output_events_tx else {
            bail!("display-only terminal has no output event channel");
        };
        let Some(generation) = self.output_generation.checked_add(1) else {
            bail!("display output generation exhausted");
        };
        let bounds = self.last_content.terminal_bounds;
        let term = new_term(
            &self.term_config,
            bounds,
            events_tx.clone(),
            self.template.alternate_scroll,
            generation,
        );
        self.output_generation = generation;
        self.term = term;
        self.output_processor = None;
        // The new emulator already has the latest requested size; older resizes can truncate it.
        self.events.clear();
        self.last_content = Content {
            terminal_bounds: bounds,
            ..Default::default()
        };
        self.last_mouse = None;
        self.mouse_down_position = None;
        self.matches.clear();
        self.selection_head = None;
        self.breadcrumb_text.clear();
        self.scroll_px = px(0.);
        self.next_link_id = 0;
        self.selection_phase = SelectionPhase::Ended;
        self.pressed_buttons.clear();
        self.drag_selection = None;
        self.hyperlink_regex_searches = RegexSearches::new(
            &self.template.path_hyperlink_regexes,
            self.template.path_hyperlink_timeout,
        );
        self.vi_mode_enabled = false;
        self.last_hyperlink_search_position = None;
        self.mouse_down_hyperlink = None;
        self.cwd_history.clear();
        self.pending_cwd_boundary = None;
        self.cwd_history_total_lines = None;
        self.write_raw_output(bytes, cx);
        cx.emit(Event::BlinkChanged(
            self.term.lock().cursor_style().blinking,
        ));
        cx.emit(Event::BreadcrumbsChanged);
        cx.emit(Event::NewNavigationTarget(None));
        cx.emit(Event::OutputReplaced);
        Ok(())
    }

    pub fn total_lines(&self) -> usize {
        total_lines(&self.term.lock_unfair())
    }

    pub fn viewport_lines(&self) -> usize {
        screen_lines(&self.term.lock_unfair())
    }

    //To test:
    //- Activate match on terminal (scrolling and selection)
    //- Editor search snapping behavior

    pub fn activate_match(&mut self, index: usize) {
        if let Some(search_match) = self.matches.get(index).cloned() {
            self.set_selection(Some(Selection::simple_range(search_match)));
            if self.vi_mode_enabled {
                self.events
                    .push_back(InternalEvent::MoveViCursorToPoint(search_match.end()));
            } else {
                self.events
                    .push_back(InternalEvent::ScrollToPoint(search_match.start()));
            }
        }
    }

    pub fn select_matches(&mut self, matches: &[Range]) {
        let matches_to_select = self
            .matches
            .iter()
            .filter(|self_match| matches.contains(self_match))
            .cloned()
            .collect::<Vec<_>>();
        for match_to_select in matches_to_select {
            self.set_selection(Some(Selection::simple_range(match_to_select)));
        }
    }

    /// Copies the selected text, which can be the whole scrollback, so don't call it per frame.
    pub fn selection_text(&self) -> Option<String> {
        selection_text(&self.term.lock_unfair())
    }

    pub fn select_all(&mut self) {
        let term = self.term.lock();
        let range = full_content_range(&term);
        drop(term);
        self.set_selection(Some(Selection::simple_range(range)));
    }

    fn set_selection(&mut self, selection: Option<Selection>) {
        self.events
            .push_back(InternalEvent::SetSelection(selection));
    }

    pub fn copy(&mut self, keep_selection: Option<bool>) {
        self.events.push_back(InternalEvent::Copy(keep_selection));
    }

    pub fn clear(&mut self) {
        self.events.push_back(InternalEvent::Clear)
    }

    pub fn shrink_to_used(&mut self) {
        shrink_to_used(&mut self.term.lock());
    }

    pub fn scroll_line_up(&mut self) {
        self.events
            .push_back(InternalEvent::Scroll(Scroll::Delta(1)));
    }

    pub fn scroll_up_by(&mut self, lines: usize) {
        self.events
            .push_back(InternalEvent::Scroll(Scroll::Delta(lines as i32)));
    }

    pub fn scroll_line_down(&mut self) {
        self.events
            .push_back(InternalEvent::Scroll(Scroll::Delta(-1)));
    }

    pub fn scroll_down_by(&mut self, lines: usize) {
        self.events
            .push_back(InternalEvent::Scroll(Scroll::Delta(-(lines as i32))));
    }

    pub fn scroll_page_up(&mut self) {
        self.events.push_back(InternalEvent::Scroll(Scroll::PageUp));
    }

    pub fn scroll_page_down(&mut self) {
        self.events
            .push_back(InternalEvent::Scroll(Scroll::PageDown));
    }

    pub fn scroll_to_top(&mut self) {
        self.events.push_back(InternalEvent::Scroll(Scroll::Top));
    }

    pub fn scroll_to_bottom(&mut self) {
        self.events.push_back(InternalEvent::Scroll(Scroll::Bottom));
    }

    pub fn scrolled_to_top(&self) -> bool {
        self.last_content.scrolled_to_top
    }

    pub fn scrolled_to_bottom(&self) -> bool {
        self.last_content.scrolled_to_bottom
    }

    ///Resize the terminal and the PTY.
    pub fn set_size(&mut self, new_bounds: TerminalBounds) {
        let new_bounds = normalize_terminal_bounds(new_bounds);

        let old_bounds = self.last_content.terminal_bounds;
        self.last_content.terminal_bounds = new_bounds;

        // Avoid spamming PTY resizes on pixel-level size changes (e.g. while dragging edges),
        // since those can generate excessive SIGWINCH/reflows and cause visible flicker.
        let requires_resize = old_bounds.num_lines() != new_bounds.num_lines()
            || old_bounds.num_columns() != new_bounds.num_columns()
            || old_bounds.cell_width != new_bounds.cell_width
            || old_bounds.line_height != new_bounds.line_height;

        if !requires_resize {
            return;
        }

        match self.events.back_mut() {
            Some(InternalEvent::Resize(pending_bounds)) => *pending_bounds = new_bounds,
            _ => self.events.push_back(InternalEvent::Resize(new_bounds)),
        }
    }

    /// Write the Input payload to the PTY, if applicable.
    /// (This is a no-op for display-only terminals.)
    fn write_to_pty(&self, input: impl Into<Cow<'static, [u8]>>) {
        let input = input.into();
        #[cfg(any(test, feature = "test-support"))]
        self.pty_write_log.borrow_mut().push(input.to_vec());
        if let TerminalType::Pty {
            resources: PtyResources::Active(pty_tx),
            ..
        } = &self.terminal_type
        {
            if log::log_enabled!(log::Level::Debug) {
                if let Ok(str) = str::from_utf8(&input) {
                    log::debug!("Writing to PTY: {:?}", str);
                } else {
                    log::debug!("Writing to PTY: {:?}", input);
                }
            }
            pty_tx.notify(input);
        }
    }

    pub fn input(&mut self, input: impl Into<Cow<'static, [u8]>>) {
        self.keyboard_input_sent = true;
        self.complete_init_command_startup_handshake();
        self.write_input(input);
    }

    /// Sends a shell-level marker command and returns a task that completes when
    /// the marker appears in terminal output. Already complete for non-PTY
    /// terminals or those whose child has exited.
    ///
    /// Call at most once per terminal: a second handshake drops the previous
    /// `Sender`, which would write the init command twice.
    pub fn start_init_command_startup_handshake(&mut self) -> Task<()> {
        if !self.is_pty() || self.child_exited.is_some() {
            return Task::ready(());
        }

        debug_assert!(
            self.init_command_startup_tx.is_none(),
            "start_init_command_startup_handshake called while a handshake is already in flight"
        );

        let (startup_tx, startup_rx) = async_channel::bounded(1);
        let startup_task = self.background_executor.spawn(async move {
            match startup_rx.recv().await {
                Ok(()) | Err(_) => {}
            }
        });

        let marker_id = NEXT_INIT_COMMAND_STARTUP_MARKER_ID.fetch_add(1, Ordering::Relaxed);
        self.init_command_startup_marker = Some(init_command_startup_marker(marker_id));
        self.init_command_startup_tx = Some(startup_tx);

        let shell_kind = self.template.shell.shell_kind(self.path_style.is_windows());
        let mut input = init_command_startup_marker_command(shell_kind, marker_id).into_bytes();
        input.push(b'\x0d');
        self.write_to_pty(input);

        startup_task
    }

    fn detect_init_command_startup_marker(&mut self) {
        let Some(marker) = self.init_command_startup_marker.as_deref() else {
            return;
        };

        let has_marker = {
            let term = self.term.lock_unfair();
            last_non_empty_lines(&term, INIT_COMMAND_STARTUP_MARKER_SEARCH_LINES)
                .iter()
                .any(|line| line.contains(marker))
        };

        if has_marker {
            self.complete_init_command_startup_handshake();
        }
    }

    fn complete_init_command_startup_handshake(&mut self) {
        self.init_command_startup_marker = None;
        if let Some(startup_tx) = self.init_command_startup_tx.take() {
            match startup_tx.try_send(()) {
                Ok(()) | Err(async_channel::TrySendError::Full(())) => {}
                Err(async_channel::TrySendError::Closed(())) => {}
            }
        }
    }

    /// Write a programmatically-generated command to the PTY as if it had been
    /// typed, without marking the terminal as having received user keyboard
    /// input.
    pub fn write_init_command(&mut self, input: impl Into<Cow<'static, [u8]>>) {
        self.write_input(input);
    }

    pub fn is_pty(&self) -> bool {
        matches!(self.terminal_type, TerminalType::Pty { .. })
    }

    pub fn write_init_command_after_startup(
        &mut self,
        input: impl Into<Cow<'static, [u8]>>,
        cx: &mut Context<Self>,
    ) -> bool {
        // Ends the handshake even if the marker was never seen (timeout
        // fallback), so detection stops scanning on every wakeup.
        self.complete_init_command_startup_handshake();

        if self.keyboard_input_sent || self.child_exited.is_some() {
            return false;
        }

        self.clear_for_init_command(cx);
        self.write_init_command(input);
        true
    }

    fn clear_for_init_command(&mut self, cx: &mut Context<Self>) {
        let mut term = self.term.lock_unfair();
        clear_saved_screen(&mut term);
        self.last_content = make_content(&term, &self.last_content);
        drop(term);
        self.reset_cwd_history();
        cx.emit(Event::Wakeup);
    }

    fn write_input(&mut self, input: impl Into<Cow<'static, [u8]>>) {
        let input = input.into();
        if !self.is_remote_terminal && input.contains(&b'\r') {
            let term = self.term.lock_unfair();
            if !is_alternate_screen(&term) {
                self.pending_cwd_boundary = Some(Self::scrollback_position(
                    term.grid().cursor.point.line.0,
                    term.history_size(),
                ));
            }
        }

        self.events.push_back(InternalEvent::Scroll(Scroll::Bottom));
        self.events.push_back(InternalEvent::SetSelection(None));
        #[cfg(any(test, feature = "test-support"))]
        self.input_log.push(input.to_vec());

        self.write_to_pty(input);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn take_input_log(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.input_log)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn take_pty_write_log(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(self.pty_write_log.get_mut())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn keyboard_input_sent(&self) -> bool {
        self.keyboard_input_sent
    }

    pub fn toggle_vi_mode(&mut self) {
        self.events.push_back(InternalEvent::ToggleViMode);
    }

    pub fn vi_motion(&mut self, keystroke: &Keystroke) {
        if !self.vi_mode_enabled {
            return;
        }

        let key: Cow<'_, str> = if keystroke.modifiers.shift {
            Cow::Owned(keystroke.key.to_uppercase())
        } else {
            Cow::Borrowed(keystroke.key.as_str())
        };

        let motion: Option<ViMotion> = match key.as_ref() {
            "h" | "left" => Some(ViMotion::Left),
            "j" | "down" => Some(ViMotion::Down),
            "k" | "up" => Some(ViMotion::Up),
            "l" | "right" => Some(ViMotion::Right),
            "w" => Some(ViMotion::WordRight),
            "b" if !keystroke.modifiers.control => Some(ViMotion::WordLeft),
            "e" => Some(ViMotion::WordRightEnd),
            "%" => Some(ViMotion::Bracket),
            "$" => Some(ViMotion::Last),
            "0" => Some(ViMotion::First),
            "^" => Some(ViMotion::FirstOccupied),
            "H" => Some(ViMotion::High),
            "M" => Some(ViMotion::Middle),
            "L" => Some(ViMotion::Low),
            "{" => Some(ViMotion::ParagraphUp),
            "}" => Some(ViMotion::ParagraphDown),
            _ => None,
        };

        if let Some(motion) = motion {
            let cursor = self.last_content.cursor.point;
            let cursor_pos = GpuiPoint {
                x: cursor.column as f32 * self.last_content.terminal_bounds.cell_width,
                y: cursor.line as f32 * self.last_content.terminal_bounds.line_height,
            };
            self.events
                .push_back(InternalEvent::UpdateSelection(cursor_pos));
            self.events.push_back(InternalEvent::ViMotion(motion));
            return;
        }

        let scroll_motion = match key.as_ref() {
            "g" => Some(Scroll::Top),
            "G" => Some(Scroll::Bottom),
            "b" if keystroke.modifiers.control => Some(Scroll::PageUp),
            "f" if keystroke.modifiers.control => Some(Scroll::PageDown),
            "d" if keystroke.modifiers.control => {
                let amount = self.last_content.terminal_bounds.line_height().to_f64() as i32 / 2;
                Some(Scroll::Delta(-amount))
            }
            "u" if keystroke.modifiers.control => {
                let amount = self.last_content.terminal_bounds.line_height().to_f64() as i32 / 2;
                Some(Scroll::Delta(amount))
            }
            _ => None,
        };

        if let Some(scroll_motion) = scroll_motion {
            self.events.push_back(InternalEvent::Scroll(scroll_motion));
            return;
        }

        match key.as_ref() {
            "v" => {
                let point = self.last_content.cursor.point;
                let selection_type = SelectionType::Simple;
                let side = SelectionSide::Right;
                let selection = Selection::new(selection_type, point, side);
                self.events
                    .push_back(InternalEvent::SetSelection(Some(selection)));
            }

            "V" => {
                let point = self.last_content.cursor.point;
                let selection_type = SelectionType::Lines;
                let side = SelectionSide::Right;
                let selection = Selection::new(selection_type, point, side);
                self.events
                    .push_back(InternalEvent::SetSelection(Some(selection)));
            }

            "escape" => {
                self.events.push_back(InternalEvent::SetSelection(None));
            }

            "y" => {
                self.copy(Some(false));
            }

            "i" => {
                self.scroll_to_bottom();
                self.toggle_vi_mode();
            }
            _ => {}
        }
    }

    pub fn try_keystroke(&mut self, keystroke: &Keystroke, option_as_meta: bool) -> bool {
        if self.vi_mode_enabled {
            self.vi_motion(keystroke);
            return true;
        }

        // Keep default terminal behavior
        let esc = to_esc_str(keystroke, self.last_content.mode, option_as_meta);
        if let Some(esc) = esc {
            match esc {
                Cow::Borrowed(string) => self.input(string.as_bytes()),
                Cow::Owned(string) => self.input(string.into_bytes()),
            };
            true
        } else {
            false
        }
    }

    pub fn try_modifiers_change(
        &mut self,
        modifiers: &Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.schedule_find_hyperlink(*modifiers, window.mouse_position(), cx);
    }

    ///Paste text into the terminal
    pub fn paste(&mut self, text: &str) {
        let paste_text = if self.last_content.mode.contains(Modes::BRACKETED_PASTE) {
            format!("{}{}{}", "\x1b[200~", text.replace('\x1b', ""), "\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };

        self.input(paste_text.into_bytes());
    }

    pub fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let term = self.term.clone();
        let mut terminal = term.lock_unfair();
        if let Some(drag_selection) = &self.drag_selection {
            restore_selection(&mut terminal, drag_selection);
        }
        if !is_alternate_screen(&terminal)
            && self
                .cwd_history_total_lines
                .is_some_and(|total_lines| terminal.total_lines() < total_lines)
        {
            self.reset_cwd_history();
        }
        //Note that the ordering of events matters for event processing
        while let Some(e) = self.events.pop_front() {
            self.process_terminal_event(&e, &mut terminal, window, cx)
        }
        self.drag_selection = if self.is_selecting_with_mouse() {
            snapshot_selection(&terminal)
        } else {
            None
        };
        if !is_alternate_screen(&terminal) {
            self.cwd_history_total_lines = Some(terminal.total_lines());
        }

        self.last_content = make_content(&terminal, &self.last_content);
        if self.last_content.grid_lines_change == GridLinesChange::Changed {
            debug_assert!(self.last_content.last_hovered_word.is_none());
            self.refresh_hovered_word(window, cx);

            // Because refresh_hovered_word() may result
            // in new events, but will not trigger a repaint
            if !self.events.is_empty() {
                cx.emit(Event::Wakeup);
            }
        }
    }

    pub fn with_renderable_cells<R>(&self, f: impl for<'a> FnOnce(RenderableCells<'a>) -> R) -> R {
        let term = self.term.lock_unfair();
        let content = term.renderable_content();
        f(RenderableCells::new(content.display_iter))
    }

    pub fn get_content(&self) -> String {
        let term = self.term.lock_unfair();
        content_text(&term)
    }

    pub fn last_n_non_empty_lines(&self, n: usize) -> Vec<String> {
        let terminal = self.term.lock_unfair();
        last_non_empty_lines(&terminal, n)
    }

    pub fn focus_in(&self) {
        if self.last_content.mode.contains(Modes::FOCUS_IN_OUT) {
            self.write_to_pty("\x1b[I".as_bytes());
        }
    }

    pub fn focus_out(&mut self) {
        if self.last_content.mode.contains(Modes::FOCUS_IN_OUT) {
            self.write_to_pty("\x1b[O".as_bytes());
        }
    }

    fn mouse_changed(&mut self, point: Point, side: SelectionSide) -> bool {
        match self.last_mouse {
            Some((old_point, old_side)) => {
                if old_point == point && old_side == side {
                    false
                } else {
                    self.last_mouse = Some((point, side));
                    true
                }
            }
            None => {
                self.last_mouse = Some((point, side));
                true
            }
        }
    }

    pub fn mouse_mode(&self, shift: bool, mode: MouseInputMode) -> bool {
        mode == MouseInputMode::ReportToTerminal
            && self.last_content.mode.intersects(Modes::MOUSE_MODE)
            && !shift
    }

    pub fn mouse_move(&mut self, e: &MouseMoveEvent, mode: MouseInputMode, cx: &mut Context<Self>) {
        let position = e.position - self.last_content.terminal_bounds.bounds.origin;
        if self.mouse_mode(e.modifiers.shift, mode) && !self.is_selecting_with_mouse() {
            // A ctrl/cmd press on a link suppressed its button-press report in
            // `mouse_down`. Since the app never saw the press, we must swallow
            // the whole gesture rather than forward later motion/release
            // reports, which would be a press-less (malformed) sequence.
            // `mouse_up` resolves it: release on the same link opens it,
            // otherwise the gesture is dropped.
            if self.mouse_down_hyperlink.is_none() {
                let (point, side) = grid_point_and_side(
                    position,
                    self.last_content.terminal_bounds,
                    self.last_content.display_offset,
                );

                if self.mouse_changed(point, side) {
                    let bytes = mouse_moved_report(
                        point,
                        e.pressed_button,
                        e.modifiers,
                        self.last_content.mode,
                    );

                    if let Some(bytes) = bytes {
                        self.write_to_pty(bytes);
                    }
                }
            }
        } else {
            self.schedule_find_hyperlink(e.modifiers, e.position, cx);
        }
        cx.notify();
    }

    fn schedule_find_hyperlink(
        &mut self,
        modifiers: Modifiers,
        position: GpuiPoint<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.selection_phase == SelectionPhase::Selecting
            || !modifiers.secondary()
            || !self.last_content.terminal_bounds.bounds.contains(&position)
        {
            self.clear_hyperlink(cx);
            return;
        }

        // Throttle hyperlink searches to avoid excessive processing
        let now = Instant::now();
        let throttle = !self
            .last_hyperlink_search_position
            .map_or(true, |last_pos| {
                // Only search if mouse moved significantly or enough time passed
                let distance_moved = ((position.x - last_pos.x).abs()
                    + (position.y - last_pos.y).abs())
                    > FIND_HYPERLINK_THROTTLE_PX;
                let time_elapsed =
                    now.duration_since(self.last_mouse_move_time) > FIND_HYPERLINK_THROTTLE;
                distance_moved || time_elapsed
            });

        #[cfg(test)]
        let throttle = if self.suppress_hyperlink_throttle_once {
            self.suppress_hyperlink_throttle_once = false;
            false
        } else {
            throttle
        };

        if throttle {
            return;
        }

        self.last_mouse_move_time = now;
        self.last_hyperlink_search_position = Some(position);
        self.events.push_back(InternalEvent::FindHyperlink(
            position - self.last_content.terminal_bounds.bounds.origin,
            false,
        ));
        cx.notify();
    }

    pub fn select_word_at_event_position(&mut self, e: &MouseDownEvent) {
        let position = e.position - self.last_content.terminal_bounds.bounds.origin;
        let (point, side) = grid_point_and_side(
            position,
            self.last_content.terminal_bounds,
            self.last_content.display_offset,
        );
        let selection = Selection::new(SelectionType::Semantic, point, side);
        self.events
            .push_back(InternalEvent::SetSelection(Some(selection)));
    }

    pub fn mouse_drag(
        &mut self,
        e: &MouseMoveEvent,
        region: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let position = e.position - self.last_content.terminal_bounds.bounds.origin;
        if self.is_selecting_with_mouse() {
            if let Some(hyperlink) = &self.mouse_down_hyperlink {
                let point = grid_point(
                    position,
                    self.last_content.terminal_bounds,
                    self.last_content.display_offset,
                );

                if hyperlink.range.contains(point) {
                    return;
                }
                self.mouse_down_hyperlink = None;
                if let Some(press_position) = self.mouse_down_position {
                    let (press_point, press_side) = grid_point_and_side(
                        press_position - self.last_content.terminal_bounds.bounds.origin,
                        self.last_content.terminal_bounds,
                        self.last_content.display_offset,
                    );
                    self.events
                        .push_back(InternalEvent::SetSelection(Some(Selection::new(
                            SelectionType::Simple,
                            press_point,
                            press_side,
                        ))));
                }
            }

            // Ignore tiny pointer movements so that a click that jitters by a
            // pixel or two (e.g. the window-focusing click) does not begin a
            // selection. Mirrors the drag threshold used by gpui's `div`.
            if self.selection_phase != SelectionPhase::Selecting
                && let Some(mouse_down_position) = self.mouse_down_position
                && (e.position - mouse_down_position).magnitude() <= SELECTION_DRAG_THRESHOLD
            {
                return;
            }

            self.selection_phase = SelectionPhase::Selecting;
            // Alacritty has the same ordering, of first updating the selection
            // then scrolling 15ms later
            self.events
                .push_back(InternalEvent::UpdateSelection(position));

            // Doesn't make sense to scroll the alt screen
            if !self.last_content.mode.contains(Modes::ALT_SCREEN) {
                let scroll_lines = match self.drag_line_delta(e, region) {
                    Some(value) => value,
                    None => return,
                };

                self.events
                    .push_back(InternalEvent::Scroll(Scroll::Delta(scroll_lines)));
            }

            cx.notify();
        }
    }

    fn drag_line_delta(&self, e: &MouseMoveEvent, region: Bounds<Pixels>) -> Option<i32> {
        let top = region.origin.y;
        let bottom = region.bottom_left().y;

        let scroll_lines = if e.position.y < top {
            let scroll_delta = (top - e.position.y).pow(1.1);
            (scroll_delta / self.last_content.terminal_bounds.line_height).ceil() as i32
        } else if e.position.y > bottom {
            let scroll_delta = -((e.position.y - bottom).pow(1.1));
            (scroll_delta / self.last_content.terminal_bounds.line_height).floor() as i32
        } else {
            return None;
        };

        Some(scroll_lines.clamp(-3, 3))
    }

    pub fn mouse_down(&mut self, e: &MouseDownEvent, mode: MouseInputMode, cx: &mut Context<Self>) {
        let position = e.position - self.last_content.terminal_bounds.bounds.origin;
        let point = grid_point(
            position,
            self.last_content.terminal_bounds,
            self.last_content.display_offset,
        );

        if e.button == MouseButton::Left
            && e.modifiers.secondary()
            && (TerminalSettings::get_global(cx).open_links_in_mouse_mode
                || !self.mouse_mode(e.modifiers.shift, mode))
        {
            self.mouse_down_hyperlink = self.find_hyperlink_at_point(point);

            if self.mouse_down_hyperlink.is_some() {
                let route = if self.mouse_mode(e.modifiers.shift, mode) {
                    PressRoute::CapturedLink
                } else {
                    self.mouse_down_position = Some(e.position);
                    PressRoute::Selection
                };
                self.pressed_buttons.insert(e.button, route);
                return;
            }
        }

        if self.mouse_mode(e.modifiers.shift, mode) {
            self.pressed_buttons
                .insert(e.button, PressRoute::Application);
            let bytes =
                mouse_button_report(point, e.button, e.modifiers, true, self.last_content.mode);

            if let Some(bytes) = bytes {
                self.write_to_pty(bytes);
            }
        } else {
            match e.button {
                MouseButton::Left => {
                    self.pressed_buttons.insert(e.button, PressRoute::Selection);
                    self.mouse_down_position = Some(e.position);
                    let (point, side) = grid_point_and_side(
                        position,
                        self.last_content.terminal_bounds,
                        self.last_content.display_offset,
                    );

                    let selection_type = match e.click_count {
                        0 => return, //This is a release
                        1 => Some(SelectionType::Simple),
                        2 => Some(SelectionType::Semantic),
                        3 => Some(SelectionType::Lines),
                        _ => None,
                    };

                    if selection_type == Some(SelectionType::Simple) && e.modifiers.shift {
                        if self.last_content.selection.is_some() {
                            // Shift+click extends the existing selection to this point.
                            self.events
                                .push_back(InternalEvent::UpdateSelection(position));
                        } else {
                            // With no selection yet, Shift is the escape hatch for
                            // selecting text while an app has mouse tracking enabled,
                            // so anchor a selection here for the drag to extend.
                            self.events.push_back(InternalEvent::SetSelection(Some(
                                Selection::new(SelectionType::Simple, point, side),
                            )));
                        }
                        return;
                    }

                    let selection = selection_type
                        .map(|selection_type| Selection::new(selection_type, point, side));

                    if let Some(selection) = selection {
                        self.events
                            .push_back(InternalEvent::SetSelection(Some(selection)));
                    }
                }
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                MouseButton::Middle => {
                    if mode == MouseInputMode::ReportToTerminal
                        && let Some(item) = cx.read_from_primary()
                    {
                        let text = item.text().unwrap_or_default();
                        self.paste(&text);
                    }
                }
                _ => {}
            }
        }
    }

    pub fn mouse_up(&mut self, e: &MouseUpEvent, cx: &Context<Self>) {
        let Some(route) = self.pressed_buttons.remove(&e.button) else {
            return;
        };
        let setting = TerminalSettings::get_global(cx);

        let position = e.position - self.last_content.terminal_bounds.bounds.origin;
        let released_inside = self
            .last_content
            .terminal_bounds
            .bounds
            .contains(&e.position);
        if e.button == MouseButton::Left
            && let Some(mouse_down_hyperlink) = self.mouse_down_hyperlink.take()
            && released_inside
        {
            let point = grid_point(
                position,
                self.last_content.terminal_bounds,
                self.last_content.display_offset,
            );

            if self
                .find_hyperlink_at_point(point)
                .is_some_and(|mouse_up_hyperlink| mouse_up_hyperlink == mouse_down_hyperlink)
            {
                self.events
                    .push_back(InternalEvent::ProcessHyperlink(mouse_down_hyperlink, true));
                self.selection_phase = SelectionPhase::Ended;
                self.last_mouse = None;
                self.mouse_down_position = None;
                return;
            }
        }

        match route {
            PressRoute::Application => self.report_mouse_release(position, e.button, e.modifiers),
            PressRoute::CapturedLink => {}
            PressRoute::Selection => {
                if setting.copy_on_select {
                    self.copy(Some(true));
                }

                if self.selection_phase == SelectionPhase::Ended
                    && released_inside
                    && e.modifiers.secondary()
                {
                    self.events
                        .push_back(InternalEvent::FindHyperlink(position, true));
                }
            }
        }

        if e.button == MouseButton::Left {
            self.selection_phase = SelectionPhase::Ended;
            self.mouse_down_position = None;
        }
        self.last_mouse = None;
    }

    pub fn abandon_mouse_press(
        &mut self,
        button: MouseButton,
        position: GpuiPoint<Pixels>,
        modifiers: Modifiers,
    ) {
        let Some(route) = self.pressed_buttons.remove(&button) else {
            return;
        };
        if route == PressRoute::Application {
            self.report_mouse_release(
                position - self.last_content.terminal_bounds.bounds.origin,
                button,
                modifiers,
            );
        }
        if button == MouseButton::Left {
            self.selection_phase = SelectionPhase::Ended;
            self.mouse_down_position = None;
            self.mouse_down_hyperlink = None;
            self.drag_selection = None;
        }
        self.last_mouse = None;
    }

    fn report_mouse_release(
        &self,
        position: GpuiPoint<Pixels>,
        button: MouseButton,
        modifiers: Modifiers,
    ) {
        let point = grid_point(
            position,
            self.last_content.terminal_bounds,
            self.last_content.display_offset,
        );

        if let Some(bytes) =
            mouse_button_report(point, button, modifiers, false, self.last_content.mode)
        {
            self.write_to_pty(bytes);
        }
    }

    ///Scroll the terminal
    pub fn scroll_wheel(
        &mut self,
        e: &ScrollWheelEvent,
        scroll_multiplier: f32,
        mode: MouseInputMode,
    ) {
        let mouse_mode = self.mouse_mode(e.shift, mode);
        let scroll_multiplier = if mouse_mode { 1. } else { scroll_multiplier };

        if let Some(scroll_lines) = self.determine_scroll_lines(e, scroll_multiplier)
            && scroll_lines != 0
        {
            if mouse_mode {
                let point = grid_point(
                    e.position - self.last_content.terminal_bounds.bounds.origin,
                    self.last_content.terminal_bounds,
                    self.last_content.display_offset,
                );

                if let Some(scrolls) = scroll_report(point, scroll_lines, e, self.last_content.mode)
                {
                    for scroll in scrolls {
                        self.write_to_pty(scroll);
                    }
                };
            } else if mode == MouseInputMode::ReportToTerminal
                && self
                    .last_content
                    .mode
                    .contains(Modes::ALT_SCREEN | Modes::ALTERNATE_SCROLL)
                && !e.shift
            {
                self.write_to_pty(alt_scroll(scroll_lines));
            } else {
                self.events
                    .push_back(InternalEvent::Scroll(Scroll::Delta(scroll_lines)));
            }
        }
    }

    fn refresh_hovered_word(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.schedule_find_hyperlink(window.modifiers(), window.mouse_position(), cx);
    }

    fn determine_scroll_lines(
        &mut self,
        e: &ScrollWheelEvent,
        scroll_multiplier: f32,
    ) -> Option<i32> {
        let line_height = self.last_content.terminal_bounds.line_height;
        match e.touch_phase {
            /* Reset scroll state on started */
            TouchPhase::Started => {
                self.scroll_px = px(0.);
                None
            }
            /* Calculate the appropriate scroll lines */
            TouchPhase::Moved => {
                let old_offset = (self.scroll_px / line_height) as i32;

                self.scroll_px += e.delta.pixel_delta(line_height).y * scroll_multiplier;

                let new_offset = (self.scroll_px / line_height) as i32;

                // Whenever we hit the edges, reset our stored scroll to 0
                // so we can respond to changes in direction quickly
                self.scroll_px %= self.last_content.terminal_bounds.height();

                Some(new_offset - old_offset)
            }
            // Cancellation does not commit a scroll, same as a plain end.
            TouchPhase::Ended | TouchPhase::Cancelled => None,
        }
    }

    pub fn find_matches(&self, searcher: Search, cx: &Context<Self>) -> Task<Vec<Range>> {
        let term = self.term.clone();
        cx.background_spawn(futures::future::lazy(move |_| {
            let term = term.lock();
            search_matches(&term, searcher)
        }))
    }

    pub fn working_directory(&self) -> Option<PathBuf> {
        if self.is_remote_terminal {
            // We can't yet reliably detect the working directory of a shell on the
            // SSH host. Until we can do that, it doesn't make sense to display
            // the working directory on the client and persist that.
            None
        } else {
            self.client_side_working_directory()
        }
    }

    /// The AI coding harness running in the foreground, if one is.
    pub fn ai_harness(&self) -> Option<&'static AiHarness> {
        ai_harness_for_command(self.foreground_process_command_name()?.as_str())
    }

    pub fn agent_state(&self) -> Option<AgentState> {
        agent_state_from_title(self.ai_harness()?, &self.breadcrumb_text)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn simulate_foreground_command(
        &mut self,
        command: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let previous_command = self.foreground_process_command_name();
        let info = match &self.terminal_type {
            TerminalType::Pty { info, .. } => info.clone(),
            TerminalType::DisplayOnly => {
                let info = Arc::new(PtyProcessInfo::new(ProcessIdGetter::new(-1, 0)));
                self.terminal_type = TerminalType::Pty {
                    resources: PtyResources::Released,
                    info: info.clone(),
                };
                info
            }
        };
        info.simulate_process(pty_info::ProcessInfo {
            name: command.to_string(),
            cwd: PathBuf::from("/project"),
            argv: vec![command.to_string()],
        });
        self.write_raw_output(format!("\x1b]0;{title}\x07").as_bytes(), cx);
        if self.foreground_process_command_name() != previous_command {
            cx.emit(Event::TitleChanged);
        }
    }

    /// Normalizes the command name of the foreground process, if one is known.
    pub fn foreground_process_command_name(&self) -> Option<String> {
        match &self.terminal_type {
            TerminalType::Pty { info, .. } => info
                .current
                .read()
                .as_ref()
                .and_then(|process| foreground_process_command_from_argv(&process.argv)),
            TerminalType::DisplayOnly => None,
        }
    }

    /// Returns the working directory of the process that's connected to the PTY.
    /// That means it returns the working directory of the local shell or program
    /// that's running inside the terminal.
    ///
    /// This does *not* return the working directory of the shell that runs on the
    /// remote host, in case Zed is connected to a remote host.
    fn client_side_working_directory(&self) -> Option<PathBuf> {
        match &self.terminal_type {
            TerminalType::Pty { info, .. } => info
                .current
                .read()
                .as_ref()
                .map(|process| process.cwd.clone()),
            TerminalType::DisplayOnly => None,
        }
    }

    pub(crate) fn record_cwd_change(&mut self, new_working_directory: PathBuf) {
        if self.is_remote_terminal {
            return;
        }

        let scrollback_position = self.pending_cwd_boundary.take().or_else(|| {
            let term = self.term.lock_unfair();
            (!is_alternate_screen(&term)).then(|| {
                Self::scrollback_position(term.grid().cursor.point.line.0, term.history_size())
            })
        });
        let Some(scrollback_position) = scrollback_position else {
            return;
        };
        self.cwd_history.push(CwdHistoryEntry {
            scrollback_position,
            working_directory: new_working_directory,
        });
    }

    fn reset_cwd_history(&mut self) {
        self.pending_cwd_boundary = None;
        self.cwd_history = self
            .working_directory()
            .map(|working_directory| {
                vec![CwdHistoryEntry {
                    scrollback_position: i32::MIN,
                    working_directory,
                }]
            })
            .unwrap_or_default();
    }

    fn cwd_at_line(&self, line: i32, history_size: usize) -> Option<PathBuf> {
        // Once the scrollback cap is reached, evictions move retained lines without changing
        // `history_size`, so stored row offsets no longer identify their original lines.
        if self.is_remote_terminal
            || self.cwd_history.is_empty()
            || history_size >= self.term_config.scrolling_history
        {
            return self.working_directory();
        }
        let scrollback_position = Self::scrollback_position(line, history_size);
        self.cwd_history
            .iter()
            .rev()
            .find(|entry| entry.scrollback_position <= scrollback_position)
            .map(|entry| entry.working_directory.clone())
            .or_else(|| self.working_directory())
    }

    fn scrollback_position(line: i32, history_size: usize) -> i32 {
        let history_size = i32::try_from(history_size).unwrap_or(i32::MAX);
        history_size.saturating_add(line)
    }

    pub fn title(&self, truncate: bool) -> String {
        self.title_override
            .as_ref()
            .map(|title_override| title_override.to_string())
            .unwrap_or_else(|| match &self.terminal_type {
                TerminalType::Pty { info, .. } => info
                    .current
                    .read()
                    .as_ref()
                    .map(|fpi| {
                        let process_file = fpi
                            .cwd
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();

                        terminal_process_title(
                            &process_file,
                            &fpi.name,
                            &fpi.argv,
                            &self.breadcrumb_text,
                            truncate,
                        )
                    })
                    .unwrap_or_else(|| "Terminal".to_string()),
                TerminalType::DisplayOnly => "Terminal".to_string(),
            })
    }

    /// Returns whether this terminal still owns its live PTY sender.
    pub fn has_active_pty_resources(&self) -> bool {
        matches!(
            self.terminal_type,
            TerminalType::Pty {
                resources: PtyResources::Active(_),
                ..
            }
        )
    }

    /// Releases live PTY resources, including the parse buffer used by
    /// [`Terminal::write_output`], while retaining process metadata and buffered
    /// output.
    ///
    /// Calling this method after the resources have already been released is a no-op.
    pub fn release_pty_resources(&mut self) {
        let TerminalType::Pty { resources, info } = &mut self.terminal_type else {
            return;
        };
        let PtyResources::Active(pty_tx) = std::mem::replace(resources, PtyResources::Released)
        else {
            return;
        };
        let info = info.clone();

        // The terminal is retained past the command, so drop the parse buffer's
        // reservation; `write_output` builds a new one if it is called again.
        self.output_processor = None;

        pty_tx.shutdown();
        info.terminate_child_process();

        let timer = self.background_executor.timer(Duration::from_millis(100));
        self.background_executor
            .spawn(async move {
                timer.await;
                info.kill_child_process();
            })
            .detach();
    }

    pub fn pid(&self) -> Option<sysinfo::Pid> {
        match &self.terminal_type {
            TerminalType::Pty { info, .. } => info.pid(),
            TerminalType::DisplayOnly => None,
        }
    }

    pub fn pid_getter(&self) -> Option<&ProcessIdGetter> {
        match &self.terminal_type {
            TerminalType::Pty { info, .. } => Some(info.pid_getter()),
            TerminalType::DisplayOnly => None,
        }
    }

    fn register_process_exit(
        &mut self,
        exit_status: Option<ExitStatus>,
        cx: &mut Context<Terminal>,
    ) {
        if let Some(tx) = &self.completion_tx {
            tx.try_send(exit_status).ok();
        }
        if let Some(e) = exit_status {
            self.child_exited = Some(e);
        }
        self.complete_init_command_startup_handshake();
        // We need to differentiate:
        // 1. User-initiated exits (typed "exit", Ctrl+D, etc.) - always close,
        //    even if the shell exits with a non-zero code (e.g. after `false`).
        // 2. Shell spawn failures (bad $SHELL) - don't close, so the user sees
        //    the error. Spawn failures never receive keyboard input.
        let should_close =
            self.keyboard_input_sent || self.child_exited.is_none_or(|e| e.code() == Some(0));
        if should_close {
            cx.emit(Event::CloseTerminal);
        } else if let Some(exit_status) = exit_status {
            self.write_process_ended(exit_status, cx);
        }
    }

    pub fn vi_mode_enabled(&self) -> bool {
        self.vi_mode_enabled
    }

    pub fn clone_builder(&self, cx: &App, cwd: Option<PathBuf>) -> Task<Result<TerminalBuilder>> {
        TerminalBuilder::new(
            cwd,
            TerminalMode::interactive(),
            self.template.shell.clone(),
            self.template.env.clone(),
            self.template.cursor_shape,
            self.template.alternate_scroll,
            self.template.max_scroll_history_lines,
            self.template.path_hyperlink_regexes.clone(),
            self.template.path_hyperlink_timeout,
            self.is_remote_terminal,
            self.template.window_id,
            cx,
            self.activation_script.clone(),
            self.path_style,
        )
    }
}

/// Converts bare LFs into CRLFs so output captured from a pipe (rather than a
/// PTY) wraps correctly in Alacritty. A PTY's line discipline performs this
/// `ONLCR` translation for us; piped output (e.g. `ls` run outside a PTY) only
/// emits `\n`, which moves Alacritty's cursor down without returning it to
/// column zero and makes the rendered output look misaligned. Alacritty has no
/// setting for this, so we insert a `\r` before each `\n` that lacks one.
fn convert_lf_to_crlf(bytes: &[u8], previous_byte_was_cr: &mut bool) -> Vec<u8> {
    let mut converted = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        if byte == b'\n' && !*previous_byte_was_cr {
            converted.push(b'\r');
        }
        converted.push(byte);
        *previous_byte_was_cr = byte == b'\r';
    }
    converted
}

/// Owns a non-PTY subprocess and the background task pumping its output
/// into the terminal emulator. Used by headless hosts (e.g. the eval CLI) where
/// PTY allocation fails with `ENOTTY`. Dropping this kills the child.
struct SubprocessHandle {
    child: Arc<parking_lot::Mutex<Option<util::process::Child>>>,
    _reader: Task<()>,
}

impl SubprocessHandle {
    fn kill(&self) {
        if let Some(child) = self.child.lock().as_mut() {
            child.kill().log_err();
        }
    }
}

/// Spawns `program`/`args` as a plain subprocess with piped stdout/stderr and
/// drives its output into `term`, mirroring what the Alacritty event loop does
/// for a PTY but without one. Used when [`HeadlessTerminal`] is enabled.
fn spawn_subprocess(
    program: String,
    args: Vec<String>,
    env: HashMap<String, String>,
    working_directory: Option<PathBuf>,
    term: Arc<AlacrittyTermLock>,
    events_tx: futures::channel::mpsc::UnboundedSender<PtyEvent>,
    executor: &BackgroundExecutor,
) -> Result<SubprocessHandle> {
    use futures::io::AsyncReadExt as _;
    use std::process::Stdio;

    let mut command = util::command::new_std_command(&program);
    command.args(&args);
    command.envs(&env);
    if let Some(directory) = &working_directory {
        command.current_dir(directory);
    }

    let mut child =
        util::process::Child::spawn(command, Stdio::null(), Stdio::piped(), Stdio::piped())?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let child = Arc::new(parking_lot::Mutex::new(Some(child)));

    let reader = executor.spawn({
        let child = child.clone();
        let executor = executor.clone();
        async move {
            // stdout and stderr are pumped concurrently, each through its own
            // parser; the shared term mutex serializes grid mutation.
            type BoxedReader = Box<dyn futures::io::AsyncRead + Unpin + Send>;
            let pump = |reader: Option<BoxedReader>| {
                let term = term.clone();
                let events_tx = events_tx.clone();
                async move {
                    let Some(mut reader) = reader else { return };
                    let mut processor = Processor::<StdSyncHandler>::new();
                    let mut buffer = [0u8; 8192];
                    let mut previous_byte_was_cr = false;
                    loop {
                        match reader.read(&mut buffer).await {
                            Ok(0) => return,
                            Err(error) => {
                                log::warn!("failed to read subprocess output: {error}");
                                return;
                            }
                            Ok(count) => {
                                let converted =
                                    convert_lf_to_crlf(&buffer[..count], &mut previous_byte_was_cr);
                                {
                                    let mut term = term.lock();
                                    processor.advance(&mut *term, &converted);
                                }
                                events_tx
                                    .unbounded_send(PtyEvent::Event(
                                        TerminalBackendEvent::Wakeup,
                                        0,
                                    ))
                                    .ok();
                            }
                        }
                    }
                }
            };
            let stdout = stdout.map(|reader| Box::new(reader) as BoxedReader);
            let stderr = stderr.map(|reader| Box::new(reader) as BoxedReader);
            futures::future::join(pump(stdout), pump(stderr)).await;

            // Both pipes are closed, so the child has exited or is about to.
            // Poll for its status without holding the lock across an await.
            let status = loop {
                let status = match child.lock().as_mut() {
                    Some(child) => match child.try_status() {
                        Ok(status) => status,
                        Err(error) => {
                            log::warn!("failed to get subprocess exit status: {error}");
                            break None;
                        }
                    },
                    None => Some(ExitStatus::default()),
                };
                match status {
                    Some(status) => break Some(status),
                    None => executor.timer(Duration::from_millis(20)).await,
                }
            };
            child.lock().take();
            let event = match status {
                Some(status) => TerminalBackendEvent::ChildExit(status),
                None => TerminalBackendEvent::Exit,
            };
            events_tx.unbounded_send(PtyEvent::Event(event, 0)).ok();
        }
    });

    Ok(SubprocessHandle {
        child,
        _reader: reader,
    })
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if let Some(subprocess) = self.subprocess.take() {
            subprocess.kill();
        }
        self.release_pty_resources();
    }
}

impl EventEmitter<Event> for Terminal {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Working,
    NeedsAttention,
    Idle,
}

/// An AI coding agent's command-line harness, named in terminal tabs.
#[derive(Debug, PartialEq, Eq)]
pub struct AiHarness {
    /// The normalized command name, as [`Terminal::foreground_process_command_name`] gives it.
    pub command: &'static str,
    pub name: &'static str,
}

const AI_HARNESSES: &[AiHarness] = &[
    AiHarness {
        command: "claude",
        name: "Claude Code",
    },
    AiHarness {
        command: "codex",
        name: "Codex",
    },
    AiHarness {
        command: "gemini",
        name: "Gemini CLI",
    },
    AiHarness {
        command: "opencode",
        name: "OpenCode",
    },
    AiHarness {
        command: "copilot",
        name: "Copilot CLI",
    },
    AiHarness {
        command: "cursor-agent",
        name: "Cursor Agent",
    },
    AiHarness {
        command: "amp",
        name: "Amp",
    },
    AiHarness {
        command: "aider",
        name: "Aider",
    },
    AiHarness {
        command: "qwen",
        name: "Qwen Code",
    },
    AiHarness {
        command: "crush",
        name: "Crush",
    },
    AiHarness {
        command: "goose",
        name: "Goose",
    },
    AiHarness {
        command: "droid",
        name: "Droid",
    },
    AiHarness {
        command: "kiro-cli",
        name: "Kiro CLI",
    },
    AiHarness {
        command: "kiro-cli-chat",
        name: "Kiro CLI",
    },
    AiHarness {
        command: "omp",
        name: "omp",
    },
];

fn terminal_process_title(
    directory: &str,
    process_name: &str,
    arguments: &[String],
    terminal_title: &str,
    truncate: bool,
) -> String {
    const MAX_CHARS: usize = 25;
    let shorten = |text: &str| {
        if truncate {
            truncate_and_trailoff(text, MAX_CHARS)
        } else {
            text.to_string()
        }
    };
    let is_harness = foreground_process_command_from_argv(arguments)
        .as_deref()
        .and_then(ai_harness_for_command)
        .is_some();
    if is_harness {
        return agent_session_title(terminal_title)
            .map(|session| shorten(&session))
            .unwrap_or_else(|| {
                if directory.is_empty() {
                    "Terminal".to_string()
                } else {
                    shorten(directory)
                }
            });
    }
    let process = match arguments.get(1..) {
        Some(arguments) if !arguments.is_empty() => {
            format!("{} {}", process_name, arguments.join(" "))
        }
        _ => process_name.to_string(),
    };
    format!("{} — {}", shorten(directory), shorten(&process))
}

/// The session name an agent CLI puts in the terminal title, without the
/// state glyph it puts before it: omp writes `π > name` (a spinner or `!` in
/// place of `>` while it works or waits), Claude Code `✳ name`.
fn agent_session_title(terminal_title: &str) -> Option<String> {
    let mut title = terminal_title.trim();
    if let Some(after_brand) = title.strip_prefix('π') {
        title = after_brand.trim_start();
    }
    let unmarked = title.strip_prefix("● ").unwrap_or(title);
    if let Some(session) = ["[ ! ] ", "[ . ] "]
        .iter()
        .find_map(|marker| unmarked.strip_prefix(marker))
    {
        title = session.trim_start();
    } else {
        let mut characters = title.chars();
        if let Some(first) = characters.next()
            && !first.is_alphanumeric()
        {
            let rest = characters.as_str();
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                title = rest.trim_start();
            }
        }
    }
    (!title.is_empty() && title.is_ascii()).then(|| title.to_string())
}

fn agent_state_from_title(harness: &AiHarness, terminal_title: &str) -> Option<AgentState> {
    let title = terminal_title.trim();
    if title.is_empty() {
        return None;
    }
    match harness.command {
        "omp" => omp_state(title),
        "claude" => claude_state(title),
        "codex" => Some(codex_state(title)),
        "gemini" => gemini_state(title),
        "qwen" => Some(qwen_state(title)),
        "cursor-agent" => cursor_agent_state(title),
        "kiro-cli" | "kiro-cli-chat" => kiro_state(title),
        _ => None,
    }
}

fn omp_state(title: &str) -> Option<AgentState> {
    let (_, after_brand) = title.split_once('π')?;
    let mut marker = after_brand
        .strip_prefix(' ')?
        .split_whitespace()
        .next()?
        .chars();
    match (marker.next()?, marker.next()) {
        ('>', None) => Some(AgentState::Idle),
        ('!', None) => Some(AgentState::NeedsAttention),
        (_, None) => Some(AgentState::Working),
        (_, Some(_)) => None,
    }
}

fn claude_state(title: &str) -> Option<AgentState> {
    if title.ends_with("awaiting input · claude agents") {
        return Some(AgentState::NeedsAttention);
    }
    match title.chars().next()? {
        '✳' => Some(AgentState::Idle),
        '◐' | '◑' | '\u{2801}'..='\u{28ff}' => Some(AgentState::Working),
        _ => None,
    }
}

fn codex_state(title: &str) -> AgentState {
    const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

    let title = title.strip_prefix("● ").unwrap_or(title);
    if title.starts_with("[ ! ] Action Required") || title.starts_with("[ . ] Action Required") {
        AgentState::NeedsAttention
    } else if title
        .split_whitespace()
        .any(|word| SPINNER_FRAMES.contains(&word))
    {
        AgentState::Working
    } else {
        AgentState::Idle
    }
}

fn gemini_state(title: &str) -> Option<AgentState> {
    match title.chars().next()? {
        '✦' | '⏲' => Some(AgentState::Working),
        '✋' => Some(AgentState::NeedsAttention),
        '◇' => Some(AgentState::Idle),
        _ => None,
    }
}

fn qwen_state(title: &str) -> AgentState {
    match title.chars().next() {
        Some('◐') => AgentState::Working,
        Some('✳') => AgentState::NeedsAttention,
        _ => AgentState::Idle,
    }
}

fn cursor_agent_state(title: &str) -> Option<AgentState> {
    let (_, status) = title.rsplit_once(" - ")?;
    match status.chars().next()? {
        '⏳' | '📤' | '📂' | '🔄' | '⌨' | '🧭' | '📋' => Some(AgentState::Working),
        '❓' | '🔐' => Some(AgentState::NeedsAttention),
        '✅' | '📝' => Some(AgentState::Idle),
        _ => None,
    }
}

fn kiro_state(title: &str) -> Option<AgentState> {
    let (marker, _) = title.split_once("kiro: ")?;
    match marker.trim_end() {
        "" => Some(AgentState::Idle),
        "◆" | "!" => Some(AgentState::NeedsAttention),
        "◐" | "◓" | "◑" | "◒" | "-" | "\\" | "|" | "/" => Some(AgentState::Working),
        _ => None,
    }
}

fn ai_harness_for_command(command: &str) -> Option<&'static AiHarness> {
    AI_HARNESSES
        .iter()
        .find(|harness| harness.command == command)
}

fn normalize_path_command_name(command: &str) -> Option<String> {
    const MAX_COMMAND_NAME_LENGTH: usize = 64;

    let command = command.trim();
    if command.is_empty()
        || command.len() > MAX_COMMAND_NAME_LENGTH
        || command.starts_with('.')
        || command.starts_with('-')
        || command.contains('/')
        || command.contains('\\')
    {
        return None;
    }

    let mut command = command.to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".ps1"] {
        if command.ends_with(suffix) {
            command.truncate(command.len() - suffix.len());
            break;
        }
    }

    if command.is_empty()
        || !command.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        return None;
    }

    Some(command)
}

fn foreground_process_command_from_argv(argv: &[String]) -> Option<String> {
    let command = argv
        .first()
        .and_then(|command| normalize_path_command_name(command));

    if !matches!(
        command.as_deref(),
        Some("node" | "python" | "python3" | "bun" | "deno")
    ) {
        return command;
    }

    argv.iter()
        .skip(1)
        .filter_map(|argument| normalize_script_command_name(argument))
        .next()
        .or(command)
}

fn normalize_script_command_name(argument: &str) -> Option<String> {
    let path = Path::new(argument);
    let file_stem = path
        .file_stem()
        .and_then(|file_stem| file_stem.to_str())
        .and_then(normalize_path_command_name)?;

    if file_stem != "index" {
        return Some(file_stem);
    }

    path.parent()
        .and_then(|parent| parent.parent())
        .and_then(|package_path| package_path.file_name())
        .and_then(|package_name| package_name.to_str())
        .and_then(|package_name| package_name.strip_suffix("-cli").or(Some(package_name)))
        .and_then(normalize_path_command_name)
}

/// Converts an 8 bit ANSI color to its GPUI equivalent.
/// Accepts `usize` for compatibility with the `alacritty::Colors` interface,
/// Other than that use case, should only be called with values in the `[0,255]` range
pub fn get_color_at_index(index: usize, theme: &Theme) -> Hsla {
    let colors = theme.colors();

    match index {
        // 0-15 are the same as the named colors above
        0 => colors.terminal_ansi_black,
        1 => colors.terminal_ansi_red,
        2 => colors.terminal_ansi_green,
        3 => colors.terminal_ansi_yellow,
        4 => colors.terminal_ansi_blue,
        5 => colors.terminal_ansi_magenta,
        6 => colors.terminal_ansi_cyan,
        7 => colors.terminal_ansi_white,
        8 => colors.terminal_ansi_bright_black,
        9 => colors.terminal_ansi_bright_red,
        10 => colors.terminal_ansi_bright_green,
        11 => colors.terminal_ansi_bright_yellow,
        12 => colors.terminal_ansi_bright_blue,
        13 => colors.terminal_ansi_bright_magenta,
        14 => colors.terminal_ansi_bright_cyan,
        15 => colors.terminal_ansi_bright_white,
        // 16-231 are a 6x6x6 RGB color cube, mapped to 0-255 using steps defined by XTerm.
        // See: https://github.com/xterm-x11/xterm-snapshots/blob/master/256colres.pl
        16..=231 => {
            let (r, g, b) = rgb_for_index(index as u8);
            rgba_color(
                if r == 0 { 0 } else { r * 40 + 55 },
                if g == 0 { 0 } else { g * 40 + 55 },
                if b == 0 { 0 } else { b * 40 + 55 },
            )
        }
        // 232-255 are a 24-step grayscale ramp from (8, 8, 8) to (238, 238, 238).
        232..=255 => {
            let i = index as u8 - 232; // Align index to 0..24
            let value = i * 10 + 8;
            rgba_color(value, value, value)
        }
        // For compatibility with the alacritty::Colors interface
        // See: https://github.com/alacritty/alacritty/blob/master/alacritty_terminal/src/term/color.rs
        256 => colors.terminal_foreground,
        257 => colors.terminal_background,
        258 => theme.players().local().cursor,
        259 => colors.terminal_ansi_dim_black,
        260 => colors.terminal_ansi_dim_red,
        261 => colors.terminal_ansi_dim_green,
        262 => colors.terminal_ansi_dim_yellow,
        263 => colors.terminal_ansi_dim_blue,
        264 => colors.terminal_ansi_dim_magenta,
        265 => colors.terminal_ansi_dim_cyan,
        266 => colors.terminal_ansi_dim_white,
        267 => colors.terminal_bright_foreground,
        268 => colors.terminal_ansi_black, // 'Dim Background', non-standard color

        _ => black(),
    }
}

/// Generates the RGB channels in [0, 5] for a given index into the 6x6x6 ANSI color cube.
///
/// See: [8 bit ANSI color](https://en.wikipedia.org/wiki/ANSI_escape_code#8-bit).
///
/// Wikipedia gives a formula for calculating the index for a given color:
///
/// ```text
/// index = 16 + 36 × r + 6 × g + b (0 ≤ r, g, b ≤ 5)
/// ```
///
/// This function does the reverse, calculating the `r`, `g`, and `b` components from a given index.
fn rgb_for_index(i: u8) -> (u8, u8, u8) {
    debug_assert!((16..=231).contains(&i));
    let i = i - 16;
    let r = (i - (i % 36)) / 36;
    let g = ((i % 36) - (i % 6)) / 6;
    let b = (i % 36) % 6;
    (r, g, b)
}

pub fn rgba_color(r: u8, g: u8, b: u8) -> Hsla {
    Rgba {
        r: (r as f32 / 255.),
        g: (g as f32 / 255.),
        b: (b as f32 / 255.),
        a: 1.,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Content, TerminalBounds, TerminalBuilder, rgb_for_index};
    use collections::HashMap;
    use gpui::{
        ClipboardItem, Entity, Pixels, ScrollDelta, TestAppContext, VisualContext,
        VisualTestContext, bounds, point, size,
    };
    use parking_lot::Mutex;
    use serde_json::json;
    use util::{shell::Shell, shell_builder::ShellBuilder, test::TempTree};

    #[test]
    fn test_init_command_startup_marker_commands_do_not_contain_marker() {
        let marker_id = 42;
        let marker = init_command_startup_marker(marker_id);

        for shell_kind in [
            ShellKind::Posix,
            ShellKind::Csh,
            ShellKind::Tcsh,
            ShellKind::Rc,
            ShellKind::Fish,
            ShellKind::PowerShell,
            ShellKind::Pwsh,
            ShellKind::Nushell,
            ShellKind::Cmd,
            ShellKind::Xonsh,
            ShellKind::Elvish,
        ] {
            let command = init_command_startup_marker_command(shell_kind, marker_id);
            assert!(
                !command.contains(&marker),
                "startup marker command for {shell_kind:?} should not contain the full marker, got {command:?}"
            );
        }
    }

    #[gpui::test]
    async fn test_spinner_frames_in_an_agent_title_leave_the_tab_title_alone(
        cx: &mut TestAppContext,
    ) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });
        let title_changes = std::rc::Rc::new(std::cell::Cell::new(0));
        let breadcrumb_changes = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            cx.subscribe(&terminal, {
                let title_changes = title_changes.clone();
                let breadcrumb_changes = breadcrumb_changes.clone();
                move |_, event, _| match event {
                    Event::TitleChanged => title_changes.set(title_changes.get() + 1),
                    Event::BreadcrumbsChanged => {
                        breadcrumb_changes.set(breadcrumb_changes.get() + 1)
                    }
                    _ => {}
                }
            })
            .detach();
        });

        terminal.update(cx, |terminal, cx| {
            for title in [
                "π ⠋ Fix login",
                "π ⠙ Fix login",
                "π ⠹ Fix login",
                "π ⠸ Fix login",
                "π > Fix login",
                "π ⠋ Review the diff",
            ] {
                terminal.process_event(TerminalBackendEvent::Title(title.to_string()), cx);
            }
        });

        assert_eq!(breadcrumb_changes.get(), 6);
        assert_eq!(
            title_changes.get(),
            2,
            "only the first title and the new session name change what the tab shows"
        );
    }

    #[gpui::test]
    async fn test_init_command_startup_marker_ignores_echoed_command(cx: &mut TestAppContext) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });
        let marker_id = 4242;
        let marker = init_command_startup_marker(marker_id);
        let command = init_command_startup_marker_command(ShellKind::Posix, marker_id);
        let (startup_tx, startup_rx) = async_channel::bounded(1);

        terminal.update(cx, |terminal, cx| {
            terminal.init_command_startup_marker = Some(marker.clone());
            terminal.init_command_startup_tx = Some(startup_tx);
            terminal.write_output(command.as_bytes(), cx);
        });
        assert!(matches!(
            startup_rx.try_recv(),
            Err(async_channel::TryRecvError::Empty)
        ));

        terminal.update(cx, |terminal, cx| {
            terminal.write_output(marker.as_bytes(), cx);
        });
        assert!(startup_rx.try_recv().is_ok());
    }

    #[test]
    fn test_normalize_path_command_name() {
        assert_eq!(normalize_path_command_name("claude"), Some("claude".into()));
        assert_eq!(normalize_path_command_name("Cargo"), Some("cargo".into()));
        assert_eq!(normalize_path_command_name("node.exe"), Some("node".into()));
        assert_eq!(
            normalize_path_command_name("my-agent_cli.1"),
            Some("my-agent_cli.1".into())
        );
        assert_eq!(normalize_path_command_name("./local-agent"), None);
        assert_eq!(normalize_path_command_name("../local-agent"), None);
        assert_eq!(normalize_path_command_name("/usr/local/bin/cargo"), None);
        assert_eq!(
            normalize_path_command_name("target\\debug\\agent.exe"),
            None
        );
        assert_eq!(normalize_path_command_name(".hidden-agent"), None);
        assert_eq!(normalize_path_command_name("agent with spaces"), None);
        assert_eq!(normalize_path_command_name("zsh"), Some("zsh".into()));
        assert_eq!(normalize_path_command_name("-zsh"), None);
        assert_eq!(normalize_path_command_name("pwsh.exe"), Some("pwsh".into()));
    }

    #[test]
    fn test_agent_tabs_show_the_session_name_from_the_title() {
        assert_eq!(
            agent_session_title("π > Explore the AGWA repo").as_deref(),
            Some("Explore the AGWA repo")
        );
        assert_eq!(
            agent_session_title("π ⠙ Fix login").as_deref(),
            Some("Fix login")
        );
        assert_eq!(agent_session_title("π: agwa").as_deref(), Some("agwa"));
        assert_eq!(
            agent_session_title("✳ Review the diff").as_deref(),
            Some("Review the diff")
        );
        assert_eq!(agent_session_title("π >"), None);
        assert_eq!(agent_session_title(""), None);
        assert_eq!(
            agent_session_title("3 tests failing").as_deref(),
            Some("3 tests failing")
        );
        assert_eq!(agent_session_title("π > Проверить tsconfig"), None);
    }

    #[test]
    fn agent_process_titles_use_session_names_without_harness_names() {
        let cases: &[(&[&str], &str, &str)] = &[
            (&["claude"], "✳ Fix login", "Fix login"),
            (
                &["node", "/opt/bin/claude"],
                "✳ Review the diff",
                "Review the diff",
            ),
            (&["omp"], "π > Explore repository", "Explore repository"),
            (&["omp"], "π ⠙ Explore repository", "Explore repository"),
            (&["codex"], "Refactor tests", "Refactor tests"),
            (
                &["codex"],
                "[ ! ] Action Required | project",
                "Action Required | project",
            ),
            (
                &["codex"],
                "● [ . ] Action Required | project",
                "Action Required | project",
            ),
            (&["gemini"], "", "project"),
            (&["claude"], "✳", "project"),
            (&["omp"], "π > Проверить tsconfig", "project"),
        ];
        for (arguments, terminal_title, expected) in cases {
            let arguments = arguments
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            for truncate in [false, true] {
                assert_eq!(
                    terminal_process_title("project", "node", &arguments, terminal_title, truncate),
                    *expected,
                    "arguments: {arguments:?}, title: {terminal_title:?}, truncate: {truncate}"
                );
            }
        }
    }

    #[test]
    fn every_known_harness_uses_the_session_or_directory() {
        for harness in AI_HARNESSES {
            let arguments = vec![harness.command.to_string()];
            for truncate in [false, true] {
                assert_eq!(
                    terminal_process_title(
                        "project",
                        harness.command,
                        &arguments,
                        "Fix login",
                        truncate
                    ),
                    "Fix login",
                    "{}",
                    harness.command
                );
                assert_eq!(
                    terminal_process_title("project", harness.command, &arguments, "", truncate),
                    "project",
                    "{}",
                    harness.command
                );
            }
        }
    }

    #[test]
    fn ordinary_process_titles_keep_truncation_behavior() {
        let arguments = vec![
            "cargo".to_string(),
            "a-very-long-command-argument-to-test".to_string(),
        ];
        assert_eq!(
            terminal_process_title(
                "very-long-project-directory-name",
                "cargo",
                &arguments,
                "",
                true
            ),
            "very-long-project-directo… — cargo a-very-long-command…"
        );
        assert_eq!(
            terminal_process_title(
                "very-long-project-directory-name",
                "cargo",
                &arguments,
                "",
                false
            ),
            "very-long-project-directory-name — cargo a-very-long-command-argument-to-test"
        );
    }

    #[test]
    fn agent_without_session_or_directory_has_a_nonempty_title() {
        let arguments = vec!["claude".to_string()];
        for truncate in [false, true] {
            assert_eq!(
                terminal_process_title("", "claude", &arguments, "", truncate),
                "Terminal"
            );
        }
    }

    #[test]
    fn agent_process_titles_truncate_only_the_short_form() {
        let arguments = vec!["claude".to_string()];
        let title = "✳ A session title that is much longer than twenty five characters";
        assert_eq!(
            terminal_process_title("project", "claude", &arguments, title, true),
            "A session title that is m…"
        );
        assert_eq!(
            terminal_process_title("project", "claude", &arguments, title, false),
            "A session title that is much longer than twenty five characters"
        );
    }

    #[test]
    fn ordinary_process_titles_keep_directory_and_command() {
        for (arguments, expected) in [
            (vec!["bash".to_string()], "project — bash"),
            (
                vec!["cargo".to_string(), "test".to_string()],
                "project — cargo test",
            ),
            (
                vec!["node".to_string(), "server.js".to_string()],
                "project — node server.js",
            ),
        ] {
            for truncate in [false, true] {
                assert_eq!(
                    terminal_process_title(
                        "project",
                        &arguments[0],
                        &arguments,
                        "unrelated title",
                        truncate
                    ),
                    expected
                );
            }
        }
    }

    #[gpui::test]
    async fn terminal_title_tracks_session_changes_and_ordinary_processes(cx: &mut TestAppContext) {
        let terminal = display_only_terminal(cx);
        let info = Arc::new(PtyProcessInfo::new(ProcessIdGetter::new(-1, 0)));
        *info.current.write() = Some(pty_info::ProcessInfo {
            name: "claude".into(),
            cwd: PathBuf::from("/project"),
            argv: vec!["claude".into()],
        });
        terminal.update(cx, |terminal, cx| {
            terminal.terminal_type = TerminalType::Pty {
                resources: PtyResources::Released,
                info: info.clone(),
            };
            assert_eq!(terminal.title(true), "project");
            terminal.process_event(TerminalBackendEvent::Title("✳ Fix login".into()), cx);
            assert_eq!(terminal.title(true), "Fix login");
            assert_eq!(terminal.title(false), "Fix login");
            terminal.process_event(TerminalBackendEvent::Title("✳ Review diff".into()), cx);
            assert_eq!(terminal.title(true), "Review diff");
            terminal.process_event(TerminalBackendEvent::ResetTitle, cx);
            assert_eq!(terminal.title(true), "project");
            *info.current.write() = Some(pty_info::ProcessInfo {
                name: "cargo".into(),
                cwd: PathBuf::from("/project"),
                argv: vec!["cargo".into(), "test".into()],
            });
            assert_eq!(terminal.title(true), "project — cargo test");
        });
    }

    #[test]
    fn agent_state_is_read_from_the_title_each_harness_writes() {
        use AgentState::{Idle, NeedsAttention, Working};

        let cases: &[(&str, &str, Option<AgentState>)] = &[
            ("omp", "π ⠙ Fix login", Some(Working)),
            ("omp", "π ⠸ Fix login", Some(Working)),
            ("omp", "π ⢰ Fix login", Some(Working)),
            ("omp", "π ⣠ Fix login", Some(Working)),
            ("omp", "π ⣄ Fix login", Some(Working)),
            ("omp", "π ⡆ Fix login", Some(Working)),
            ("omp", "π ⠇ Fix login", Some(Working)),
            ("omp", "π ⠋ Fix login", Some(Working)),
            ("omp", "π ⠁ Fix login", Some(Working)),
            ("omp", "π ⠂ Fix login", Some(Working)),
            ("omp", "π ⠄ Fix login", Some(Working)),
            ("omp", "π ⠠ Fix login", Some(Working)),
            ("omp", "π ⠐ Fix login", Some(Working)),
            ("omp", "π ⠈ Fix login", Some(Working)),
            ("omp", "π ○ Fix login", Some(Working)),
            ("omp", "π ◔ Fix login", Some(Working)),
            ("omp", "π ◑ Fix login", Some(Working)),
            ("omp", "π ◕ Fix login", Some(Working)),
            ("omp", "π ● Fix login", Some(Working)),
            ("omp", "π - Fix login", Some(Working)),
            ("omp", "π \\ Fix login", Some(Working)),
            ("omp", "π | Fix login", Some(Working)),
            ("omp", "π / Fix login", Some(Working)),
            ("omp", "π : Fix login", Some(Working)),
            ("omp", "π > Fix login", Some(Idle)),
            ("omp", "π ! Fix login", Some(NeedsAttention)),
            ("omp", "work box π ⠙ Fix login", Some(Working)),
            ("omp", "[ssh] π ! Fix login", Some(NeedsAttention)),
            ("omp", "π >", Some(Idle)),
            ("omp", "π !", Some(NeedsAttention)),
            ("omp", "π ⠙", Some(Working)),
            ("omp", "π > Fix ! and > and π ! here", Some(Idle)),
            ("omp", "π ! π > Fix", Some(NeedsAttention)),
            ("omp", "π ⠙ !> π", Some(Working)),
            ("omp", "π: Fix login", None),
            ("omp", "π", None),
            ("omp", "Fix login", None),
            ("omp", "", None),
            ("claude", "✳ Claude Code", Some(Idle)),
            ("claude", "✳ Fix login", Some(Idle)),
            ("claude", "◐ Fix login", Some(Working)),
            ("claude", "◑ Fix login", Some(Working)),
            ("claude", "⠂ Fix login", Some(Working)),
            ("claude", "⠐ Fix login", Some(Working)),
            (
                "claude",
                "2 awaiting input · claude agents",
                Some(NeedsAttention),
            ),
            ("claude", "claude agents", None),
            ("claude", "Fix login", None),
            ("claude", "", None),
            ("codex", "⠋ Fix login | project", Some(Working)),
            ("codex", "⠏ project", Some(Working)),
            ("codex", "project ⠙ Fix login", Some(Working)),
            ("codex", "● ⠹ project", Some(Working)),
            (
                "codex",
                "[ ! ] Action Required | Fix login | project",
                Some(NeedsAttention),
            ),
            (
                "codex",
                "[ . ] Action Required | project",
                Some(NeedsAttention),
            ),
            (
                "codex",
                "● [ ! ] Action Required | project",
                Some(NeedsAttention),
            ),
            ("codex", "Fix login | project", Some(Idle)),
            ("codex", "project", Some(Idle)),
            ("codex", "", None),
            ("gemini", "✦  Working… (project)     ", Some(Working)),
            ("gemini", "✦  Reading the tests (project)", Some(Working)),
            ("gemini", "⏲  Working… (project)", Some(Working)),
            (
                "gemini",
                "✋  Action Required (project)",
                Some(NeedsAttention),
            ),
            ("gemini", "◇  Ready (project)", Some(Idle)),
            ("gemini", "Gemini CLI (project)", None),
            ("qwen", "◐\u{fe0e} Fix login    ", Some(Working)),
            ("qwen", "✳\u{fe0e} Fix login", Some(NeedsAttention)),
            ("qwen", "Fix login", Some(Idle)),
            ("qwen", "Qwen - project", Some(Idle)),
            ("qwen", "", None),
            ("cursor-agent", "Fix login - ⏳ Working ·..", Some(Working)),
            (
                "cursor-agent",
                "Cursor Agent - ⌨\u{fe0f} Running shell command",
                Some(Working),
            ),
            ("cursor-agent", "Fix login - 🧭 Planning", Some(Working)),
            (
                "cursor-agent",
                "Fix - login - 🔐 Waiting for confirmation",
                Some(NeedsAttention),
            ),
            (
                "cursor-agent",
                "Fix login - ❓ Waiting for you",
                Some(NeedsAttention),
            ),
            ("cursor-agent", "Fix login - ✅ Ready (feature)", Some(Idle)),
            ("cursor-agent", "Fix login - Planning", None),
            ("cursor-agent", "Fix login", None),
            ("kiro-cli", "◐ kiro: Fix login", Some(Working)),
            ("kiro-cli", "◓ kiro: Fix login", Some(Working)),
            ("kiro-cli", "◑ kiro: Fix login", Some(Working)),
            ("kiro-cli", "◒ kiro: Fix login", Some(Working)),
            ("kiro-cli", "/ kiro: Fix login", Some(Working)),
            ("kiro-cli", "◆ kiro: Fix login", Some(NeedsAttention)),
            ("kiro-cli", "! kiro: Fix login", Some(NeedsAttention)),
            ("kiro-cli", "kiro: ~/project", Some(Idle)),
            ("kiro-cli", "~/project", None),
            ("kiro-cli-chat", "◐ kiro: Fix login", Some(Working)),
            ("kiro-cli-chat", "kiro: Fix login", Some(Idle)),
        ];
        for (command, title, expected) in cases {
            let harness = ai_harness_for_command(command).expect("a known harness");
            assert_eq!(
                agent_state_from_title(harness, title),
                *expected,
                "command: {command}, title: {title:?}"
            );
        }
    }

    #[test]
    fn harnesses_that_report_no_state_have_no_agent_state() {
        for command in [
            "opencode", "copilot", "amp", "aider", "crush", "goose", "droid",
        ] {
            let harness = ai_harness_for_command(command).expect("a known harness");
            for title in [
                "Fix login",
                "OC | Fix login",
                "OpenCode",
                "crush ~/project",
                "🪿 project",
                "⠋ Fix login",
            ] {
                assert_eq!(
                    agent_state_from_title(harness, title),
                    None,
                    "command: {command}, title: {title:?}"
                );
            }
        }
    }

    #[gpui::test]
    async fn agent_state_needs_a_harness_in_the_foreground(cx: &mut TestAppContext) {
        let terminal = display_only_terminal(cx);
        for (command, title, expected) in [
            ("cargo", "π ⠙ Fix login", None),
            ("omp", "π ⠙ Fix login", Some(AgentState::Working)),
            ("zsh", "", None),
        ] {
            terminal.update(cx, |terminal, cx| {
                terminal.simulate_foreground_command(command, title, cx)
            });
            cx.run_until_parked();
            assert_eq!(
                terminal.read_with(cx, |terminal, _| terminal.agent_state()),
                expected,
                "command: {command}"
            );
        }
    }

    #[gpui::test]
    async fn agent_state_survives_the_title_the_emulator_sends_again(cx: &mut TestAppContext) {
        let terminal = display_only_terminal(cx);
        terminal.update(cx, |terminal, cx| {
            terminal.simulate_foreground_command("omp", "π ⠙ Fix login", cx)
        });
        cx.run_until_parked();
        terminal.update(cx, |terminal, _| {
            terminal.set_cursor_shape(SettingsCursorShape::Hollow)
        });
        cx.run_until_parked();
        assert_eq!(
            terminal.read_with(cx, |terminal, _| terminal.agent_state()),
            Some(AgentState::Working)
        );
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_agent_state_follows_the_title_of_a_real_process(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (terminal, completion_rx) = build_test_terminal_with_arguments(
            cx,
            "bash".to_string(),
            vec![
                "-c".to_string(),
                r#"exec -a omp bash -c 'printf "\033]0;π ⠙ Fix login\007"; read -r -t 30'"#
                    .to_string(),
            ],
        )
        .await;

        let mut state = None;
        for _ in 0..500 {
            state = terminal.update(cx, |terminal, _| {
                if let TerminalType::Pty { info, .. } = &terminal.terminal_type {
                    info.load_for_test();
                }
                terminal.agent_state()
            });
            if state == Some(AgentState::Working) {
                break;
            }
            cx.background_executor
                .timer(Duration::from_millis(10))
                .await;
        }
        assert_eq!(state, Some(AgentState::Working));

        terminal.update(cx, |terminal, _| terminal.input(b"\n".to_vec()));
        assert!(
            completion_rx.recv().await.ok().flatten().is_some(),
            "expected terminal completion after the fake agent reads a line"
        );
    }

    #[gpui::test]
    async fn resetting_a_session_title_notifies_tabs_once(cx: &mut TestAppContext) {
        let terminal = display_only_terminal(cx);
        let changes = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            cx.subscribe(&terminal, {
                let changes = changes.clone();
                move |_, event, _| {
                    if matches!(event, Event::TitleChanged) {
                        changes.set(changes.get() + 1);
                    }
                }
            })
            .detach();
        });
        terminal.update(cx, |terminal, cx| {
            terminal.process_event(TerminalBackendEvent::Title("π > Fix login".into()), cx);
            terminal.process_event(TerminalBackendEvent::ResetTitle, cx);
            terminal.process_event(TerminalBackendEvent::ResetTitle, cx);
        });
        assert_eq!(changes.get(), 2);
    }

    #[gpui::test]
    async fn repeating_the_current_title_emits_nothing(cx: &mut TestAppContext) {
        let terminal = display_only_terminal(cx);
        let events = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            cx.subscribe(&terminal, {
                let events = events.clone();
                move |_, _, _| events.set(events.get() + 1)
            })
            .detach();
        });
        let title = |title: &str| TerminalBackendEvent::Title(title.into());

        terminal.update(cx, |terminal, cx| {
            terminal.process_event(TerminalBackendEvent::ResetTitle, cx)
        });
        assert_eq!(events.get(), 0);

        terminal.update(cx, |terminal, cx| {
            terminal.process_event(title("π > Fix login"), cx)
        });
        assert_eq!(events.get(), 2);

        terminal.update(cx, |terminal, cx| {
            terminal.process_event(title("π > Fix login"), cx)
        });
        assert_eq!(events.get(), 2);

        terminal.update(cx, |terminal, cx| {
            terminal.process_event(title("π > Review diff"), cx)
        });
        assert_eq!(events.get(), 4);
    }

    #[test]
    fn test_ai_harnesses_are_named_whatever_runs_them() {
        let harness_name = |argv: &[&str]| {
            let argv = argv.iter().map(ToString::to_string).collect::<Vec<_>>();
            foreground_process_command_from_argv(&argv)
                .as_deref()
                .and_then(ai_harness_for_command)
                .map(|harness| harness.name)
        };
        assert_eq!(harness_name(&["claude"]), Some("Claude Code"));
        assert_eq!(
            harness_name(&["node", "/opt/homebrew/bin/claude", "--continue"]),
            Some("Claude Code")
        );
        assert_eq!(
            harness_name(&[
                "node",
                "/opt/homebrew/lib/node_modules/@google/gemini-cli/dist/index.js"
            ]),
            Some("Gemini CLI")
        );
        assert_eq!(harness_name(&["codex", "exec"]), Some("Codex"));
        assert_eq!(harness_name(&["opencode"]), Some("OpenCode"));
        assert_eq!(harness_name(&["kiro-cli", "chat"]), Some("Kiro CLI"));
        assert_eq!(harness_name(&["kiro-cli-chat"]), Some("Kiro CLI"));
        assert_eq!(harness_name(&["omp", "--model", "opus"]), Some("omp"));
        assert_eq!(harness_name(&["zsh"]), None);
        assert_eq!(harness_name(&["node", "server.js"]), None);
    }

    #[test]
    fn test_foreground_process_command_from_interpreter_wrapper() {
        assert_eq!(
            foreground_process_command_from_argv(&[
                "node".to_string(),
                "/opt/homebrew/lib/node_modules/@google/gemini-cli/dist/index.js".to_string(),
            ]),
            Some("gemini".to_string())
        );
        assert_eq!(
            foreground_process_command_from_argv(&[
                "python3".to_string(),
                "/Users/me/.local/bin/codex.py".to_string(),
            ]),
            Some("codex".to_string())
        );
        assert_eq!(
            foreground_process_command_from_argv(&[
                "node".to_string(),
                "/Users/me/private-project/scripts/customer-data-export.js".to_string(),
            ]),
            Some("customer-data-export".to_string())
        );
    }

    #[cfg(not(target_os = "windows"))]
    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    /// Helper to build a test terminal running a shell command.
    async fn build_test_terminal(
        cx: &mut TestAppContext,
        command: &str,
        args: &[&str],
    ) -> (
        Entity<Terminal>,
        async_channel::Receiver<Option<ExitStatus>>,
    ) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let (program, args) =
            ShellBuilder::new(&Shell::System, false).build(Some(command.to_owned()), &args);
        build_test_terminal_with_arguments(cx, program, args).await
    }

    async fn build_test_terminal_with_arguments(
        cx: &mut TestAppContext,
        program: String,
        args: Vec<String>,
    ) -> (
        Entity<Terminal>,
        async_channel::Receiver<Option<ExitStatus>>,
    ) {
        let (completion_tx, completion_rx) = async_channel::bounded(1);
        let builder = cx
            .update(|cx| {
                TerminalBuilder::new(
                    None,
                    TerminalMode::interactive_with_completion(completion_tx),
                    Shell::WithArguments {
                        program,
                        args,
                        title_override: None,
                    },
                    HashMap::default(),
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    vec![],
                    Duration::ZERO,
                    false,
                    0,
                    cx,
                    vec![],
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        (cx.new(|cx| builder.subscribe(cx)), completion_rx)
    }

    /// Builds a non-PTY (`no_pty`) terminal, exercising the path used by
    /// headless hosts (e.g. the eval CLI) where PTY allocation fails with
    /// `ENOTTY`. The command runs as a plain subprocess whose piped output is
    /// pumped into the emulator.
    #[cfg(not(target_os = "windows"))]
    async fn build_test_subprocess_terminal(
        cx: &mut TestAppContext,
        program: String,
        args: Vec<String>,
    ) -> (
        Entity<Terminal>,
        async_channel::Receiver<Option<ExitStatus>>,
    ) {
        let (completion_tx, completion_rx) = async_channel::bounded(1);
        let builder = cx
            .update(|cx| {
                cx.set_global(HeadlessTerminal(true));
                TerminalBuilder::new(
                    None,
                    TerminalMode::interactive_with_completion(completion_tx),
                    Shell::WithArguments {
                        program,
                        args,
                        title_override: None,
                    },
                    HashMap::default(),
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    vec![],
                    Duration::ZERO,
                    false,
                    0,
                    cx,
                    vec![],
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        (cx.new(|cx| builder.subscribe(cx)), completion_rx)
    }

    #[test]
    fn test_convert_lf_to_crlf_preserves_split_crlf() {
        let mut previous_byte_was_cr = false;
        assert_eq!(
            convert_lf_to_crlf(b"one\n", &mut previous_byte_was_cr),
            b"one\r\n"
        );
        assert!(!previous_byte_was_cr);

        let mut previous_byte_was_cr = false;
        assert_eq!(
            convert_lf_to_crlf(b"two\r", &mut previous_byte_was_cr),
            b"two\r"
        );
        assert!(previous_byte_was_cr);
        assert_eq!(
            convert_lf_to_crlf(b"\nthree", &mut previous_byte_was_cr),
            b"\nthree"
        );
        assert!(!previous_byte_was_cr);
    }

    /// Regression test for the agent terminal failing with `Not a tty (os error
    /// 25)` in headless/eval sandboxes: a `no_pty` terminal must run
    /// without a PTY, capture stdout, and report its exit status.
    #[gpui::test]
    async fn test_no_pty_terminal_captures_output(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (program, args) = ShellBuilder::new(&Shell::System, false)
            .non_interactive()
            .build(Some("echo hello-from-subprocess".to_owned()), &[]);
        let (terminal, completion_rx) = build_test_subprocess_terminal(cx, program, args).await;

        assert!(
            !terminal.update(cx, |term, _| term.is_pty()),
            "no_pty terminal should not be PTY-backed"
        );
        assert_eq!(
            completion_rx.recv().await.ok().flatten(),
            Some(ExitStatus::default())
        );
        assert_content_eventually(&terminal, "hello-from-subprocess", cx).await;
        terminal.update(cx, |terminal, cx| {
            assert!(terminal.replace_display_output(b"replacement", cx).is_err());
            assert!(terminal.get_content().contains("hello-from-subprocess"));
        });
    }

    fn init_terminal_test(cx: &mut TestAppContext, output: &[u8]) -> Entity<Terminal> {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
        });

        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        terminal.update(cx, |terminal, cx| {
            terminal.write_output(output, cx);
        });

        cx.run_until_parked();

        terminal.update(cx, |terminal, _cx| {
            let term_lock = terminal.term.lock();
            terminal.last_content = make_content(&term_lock, &terminal.last_content);
            drop(term_lock);

            let terminal_bounds = TerminalBounds::new(
                px(20.0),
                px(10.0),
                bounds(point(px(0.0), px(0.0)), size(px(400.0), px(400.0))),
            );
            terminal.last_content.terminal_bounds = terminal_bounds;
            terminal.events.clear();
            terminal.take_pty_write_log();
        });

        terminal
    }

    fn init_terminal_test_with_window<'a>(
        cx: &'a mut TestAppContext,
        initial_content: &[u8],
    ) -> (Entity<Terminal>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
        });

        cx.executor().allow_parking();

        let window = cx.add_empty_window();
        let builder = window.update(|window, cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                window.window_handle().window_id().as_u64(),
                cx.background_executor(),
                PathStyle::local(),
            )
        });
        let terminal = window.new(|cx| builder.subscribe(cx));

        terminal.update(window, |term, cx| {
            term.write_output(initial_content, cx);
        });

        (terminal, window)
    }

    fn left_mouse_down_at(
        terminal: &mut Terminal,
        position: GpuiPoint<Pixels>,
        cx: &mut Context<Terminal>,
    ) {
        let mouse_down = MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: true,
        };
        terminal.mouse_down(&mouse_down, MouseInputMode::ReportToTerminal, cx);
    }

    fn left_mouse_up_at(
        terminal: &mut Terminal,
        position: GpuiPoint<Pixels>,
        cx: &mut Context<Terminal>,
    ) {
        let mouse_up = MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count: 1,
        };
        terminal.mouse_up(&mouse_up, cx);
    }

    fn left_mouse_drag_to(
        terminal: &mut Terminal,
        position: GpuiPoint<Pixels>,
        cx: &mut Context<Terminal>,
    ) {
        let region = terminal.last_content.terminal_bounds.bounds;
        let drag_event = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        };
        terminal.mouse_drag(&drag_event, region, cx);
    }

    /// A left click that jitters by a pixel or two (e.g. the window-focusing
    /// click) must not begin a selection, otherwise `copy_on_select` would
    /// overwrite the clipboard. Regression test for #58970.
    #[gpui::test]
    async fn test_terminal_click_jitter_does_not_start_selection(cx: &mut TestAppContext) {
        let terminal = init_terminal_test(cx, b"hello world\r\n");

        terminal.update(cx, |terminal, cx| {
            left_mouse_down_at(terminal, point(px(50.0), px(10.0)), cx);
            terminal.events.clear();

            // One pixel of movement is below the drag threshold.
            left_mouse_drag_to(terminal, point(px(51.0), px(10.0)), cx);

            assert!(
                !terminal
                    .events
                    .iter()
                    .any(|event| matches!(event, InternalEvent::UpdateSelection(_))),
                "a sub-threshold click jitter should not start a selection"
            );
            assert!(terminal.selection_phase == SelectionPhase::Ended);
        });
    }

    /// A deliberate drag past the threshold must still start a selection.
    #[gpui::test]
    async fn test_terminal_deliberate_drag_starts_selection(cx: &mut TestAppContext) {
        let terminal = init_terminal_test(cx, b"hello world\r\n");

        terminal.update(cx, |terminal, cx| {
            left_mouse_down_at(terminal, point(px(50.0), px(10.0)), cx);
            terminal.events.clear();

            // Well beyond the drag threshold.
            left_mouse_drag_to(terminal, point(px(90.0), px(10.0)), cx);

            assert!(
                terminal
                    .events
                    .iter()
                    .any(|event| matches!(event, InternalEvent::UpdateSelection(_))),
                "a deliberate drag should start a selection"
            );
            assert!(terminal.selection_phase == SelectionPhase::Selecting);
        });
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    #[gpui::test]
    async fn test_local_selection_does_not_paste_primary_selection(cx: &mut TestAppContext) {
        let terminal = init_terminal_test(cx, b"hello world\r\n");
        terminal.update(cx, |terminal, cx| {
            cx.write_to_primary(ClipboardItem::new_string("primary selection".into()));
            let event = MouseDownEvent {
                button: MouseButton::Middle,
                position: point(px(50.), px(10.)),
                modifiers: Modifiers::none(),
                click_count: 1,
                first_mouse: true,
            };
            terminal.mouse_down(&event, MouseInputMode::LocalSelection, cx);
            assert!(terminal.take_input_log().is_empty());
            assert!(terminal.take_pty_write_log().is_empty());

            terminal.mouse_down(&event, MouseInputMode::ReportToTerminal, cx);
            assert_eq!(
                terminal.take_input_log(),
                vec![b"primary selection".to_vec()]
            );
            assert_eq!(
                terminal.take_pty_write_log(),
                vec![b"primary selection".to_vec()]
            );
        });
    }

    #[gpui::test]
    async fn test_local_selection_scrolls_without_terminal_reports(cx: &mut TestAppContext) {
        let mut output = Vec::new();
        output.extend_from_slice(b"\x1b[?1002h\x1b[?1006h");
        for line in 0..80 {
            output.extend_from_slice(format!("scrollback line {line}\r\n").as_bytes());
        }
        let (terminal, cx) = init_terminal_test_with_window(cx, &output);
        cx.run_until_parked();

        cx.update_window_entity(&terminal, |terminal, window, cx| {
            terminal.sync(window, cx);
            assert!(terminal.last_content.mode.intersects(Modes::MOUSE_MODE));
            assert_eq!(display_offset(&terminal.term.lock()), 0);

            let scroll_event = ScrollWheelEvent {
                position: point(px(50.0), px(10.0)),
                delta: ScrollDelta::Lines(point(0.0, 1.0)),
                ..Default::default()
            };

            terminal.scroll_wheel(&scroll_event, 1.0, MouseInputMode::LocalSelection);
            terminal.sync(window, cx);
            assert!(display_offset(&terminal.term.lock()) > 0);
            assert!(terminal.take_input_log().is_empty());
            assert!(terminal.take_pty_write_log().is_empty());

            terminal.scroll_wheel(&scroll_event, 1.0, MouseInputMode::ReportToTerminal);
            assert!(!terminal.take_pty_write_log().is_empty());

            terminal.write_output(b"\x1b[?1049h\x1b[?1007h", cx);
        });
        cx.run_until_parked();

        cx.update_window_entity(&terminal, |terminal, window, cx| {
            terminal.sync(window, cx);
            assert!(
                terminal
                    .last_content
                    .mode
                    .contains(Modes::ALT_SCREEN | Modes::ALTERNATE_SCROLL)
            );
            assert_eq!(display_offset(&terminal.term.lock()), 0);

            let scroll_event = ScrollWheelEvent {
                position: point(px(50.0), px(10.0)),
                delta: ScrollDelta::Lines(point(0.0, 1.0)),
                ..Default::default()
            };
            terminal.scroll_wheel(&scroll_event, 1.0, MouseInputMode::LocalSelection);
            terminal.sync(window, cx);
            assert_eq!(display_offset(&terminal.term.lock()), 0);
            assert!(terminal.take_input_log().is_empty());
            assert!(terminal.take_pty_write_log().is_empty());
        });
    }

    /// With mouse tracking active (e.g. htop), Shift is the escape hatch to
    /// select terminal text. Shift+drag must start a selection rather than being
    /// swallowed as a "extend existing selection" no-op. Regression test for #60254.
    #[gpui::test]
    async fn test_terminal_shift_drag_selects_while_mouse_tracking(cx: &mut TestAppContext) {
        // `?1002h` enables button-event mouse tracking, `?1006h` selects SGR encoding.
        let terminal = init_terminal_test(cx, b"\x1b[?1002h\x1b[?1006hhello world\r\n");

        terminal.update(cx, |terminal, cx| {
            assert!(
                terminal.last_content.mode.intersects(Modes::MOUSE_MODE),
                "mouse tracking should be active"
            );

            let shift = Modifiers {
                shift: true,
                ..Modifiers::none()
            };
            terminal.mouse_down(
                &MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(50.0), px(10.0)),
                    modifiers: shift,
                    click_count: 1,
                    first_mouse: true,
                },
                MouseInputMode::ReportToTerminal,
                cx,
            );

            // With no selection yet, the shift press must anchor a new selection
            // so the following drag has something to extend.
            assert!(
                terminal
                    .events
                    .iter()
                    .any(|event| matches!(event, InternalEvent::SetSelection(Some(_)))),
                "shift+click with no existing selection should anchor a selection"
            );
            terminal.events.clear();

            let region = terminal.last_content.terminal_bounds.bounds;
            terminal.mouse_drag(
                &MouseMoveEvent {
                    position: point(px(90.0), px(10.0)),
                    pressed_button: Some(MouseButton::Left),
                    modifiers: shift,
                },
                region,
                cx,
            );

            assert!(
                terminal
                    .events
                    .iter()
                    .any(|event| matches!(event, InternalEvent::UpdateSelection(_))),
                "shift+drag should extend the selection while mouse tracking is active"
            );
            assert!(terminal.selection_phase == SelectionPhase::Selecting);
        });
    }

    /// Shift+click with a selection already on screen must keep extending it
    /// (the behavior added in #25143), not re-anchor a fresh one.
    #[gpui::test]
    async fn test_terminal_shift_click_extends_existing_selection(cx: &mut TestAppContext) {
        let terminal = init_terminal_test(cx, b"hello world\r\n");

        terminal.update(cx, |terminal, cx| {
            // A visible selection, as a sync would have populated in production.
            terminal.last_content.selection = Some(SelectionRange {
                start: Point::new(0, 0),
                end: Point::new(0, 5),
                is_block: false,
            });
            terminal.events.clear();

            terminal.mouse_down(
                &MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(90.0), px(10.0)),
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::none()
                    },
                    click_count: 1,
                    first_mouse: true,
                },
                MouseInputMode::ReportToTerminal,
                cx,
            );

            assert!(
                terminal
                    .events
                    .iter()
                    .any(|event| matches!(event, InternalEvent::UpdateSelection(_))),
                "shift+click with an existing selection should extend it"
            );
            assert!(
                !terminal
                    .events
                    .iter()
                    .any(|event| matches!(event, InternalEvent::SetSelection(Some(_)))),
                "shift+click should extend, not re-anchor, an existing selection"
            );
        });
    }

    #[gpui::test]
    async fn test_basic_terminal(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (terminal, completion_rx) = build_test_terminal(cx, "echo", &["hello"]).await;
        assert_eq!(
            completion_rx.recv().await.ok().flatten(),
            Some(ExitStatus::default())
        );
        assert_content_eventually(&terminal, "hello", cx).await;

        // Inject additional output directly into the emulator (display-only path)
        terminal.update(cx, |term, cx| {
            term.write_output(b"\nfrom_injection", cx);
        });

        let content_after = terminal.update(cx, |term, _| term.get_content());
        assert!(
            content_after.contains("from_injection"),
            "expected injected output to appear, got: {content_after}"
        );
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_foreground_process_command_tracks_path_command(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (terminal, completion_rx) =
            build_test_terminal_with_arguments(cx, "sleep".to_string(), vec!["1".to_string()])
                .await;

        assert_foreground_process_command_eventually(&terminal, "sleep", cx).await;

        assert!(
            completion_rx.recv().await.ok().flatten().is_some(),
            "expected terminal completion after sleep exits"
        );
    }

    #[gpui::test]
    async fn test_shell_does_not_inherit_the_variables_it_sets_itself(cx: &mut TestAppContext) {
        init_test(cx);
        cx.executor().allow_parking();

        let env = HashMap::from_iter([
            ("FPATH".to_string(), "/inherited/functions".to_string()),
            ("FLINT_TEST_VARIABLE".to_string(), "kept".to_string()),
        ]);
        let builder = cx
            .update(|cx| {
                TerminalBuilder::new(
                    None,
                    TerminalMode::interactive(),
                    Shell::WithArguments {
                        program: "/bin/sh".to_string(),
                        args: vec![
                            "-c".to_string(),
                            "echo \"fpath=[$FPATH] other=[$FLINT_TEST_VARIABLE]\"; sleep 5"
                                .to_string(),
                        ],
                        title_override: None,
                    },
                    env,
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    vec![],
                    Duration::ZERO,
                    false,
                    0,
                    cx,
                    vec![],
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        let terminal = cx.new(|cx| builder.subscribe(cx));

        assert_content_eventually(&terminal, "other=[kept]", cx).await;
        let content = terminal.update(cx, |terminal, _| terminal.get_content());
        assert!(
            !content.contains("/inherited/functions"),
            "the shell got the FPATH of another shell: {content}"
        );
    }

    #[gpui::test(iterations = 10)]
    async fn test_terminal_eof(cx: &mut TestAppContext) {
        init_test(cx);

        cx.executor().allow_parking();

        let (completion_tx, completion_rx) = async_channel::unbounded();
        let builder = cx
            .update(|cx| {
                TerminalBuilder::new(
                    None,
                    TerminalMode::interactive_with_completion(completion_tx),
                    Shell::System,
                    HashMap::default(),
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    vec![],
                    Duration::ZERO,
                    false,
                    0,
                    cx,
                    Vec::new(),
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        // Build an empty command, which will result in a tty shell spawned.
        let terminal = cx.new(|cx| builder.subscribe(cx));

        let (event_tx, event_rx) = async_channel::unbounded::<Event>();
        cx.update(|cx| {
            cx.subscribe(&terminal, move |_, e, _| {
                event_tx.send_blocking(e.clone()).unwrap();
            })
        })
        .detach();
        cx.background_spawn(async move {
            assert_eq!(
                completion_rx.recv().await.unwrap(),
                Some(ExitStatus::default()),
                "EOF should result in the tty shell exiting successfully",
            );
        })
        .detach();

        let first_event = event_rx.recv().await.expect("No wakeup event received");

        terminal.update(cx, |terminal, _| {
            let success = terminal.try_keystroke(&Keystroke::parse("ctrl-d").unwrap(), false);
            assert!(success, "Should have registered ctrl-d sequence");
        });

        let mut all_events = vec![first_event];
        while let Ok(new_event) = event_rx.recv().await {
            all_events.push(new_event.clone());
            if new_event == Event::CloseTerminal {
                break;
            }
        }
        assert!(
            all_events.contains(&Event::CloseTerminal),
            "EOF command sequence should have triggered a TTY terminal exit, but got events: {all_events:?}",
        );
    }

    #[gpui::test(iterations = 10)]
    async fn test_terminal_closes_after_nonzero_exit(cx: &mut TestAppContext) {
        init_test(cx);

        cx.executor().allow_parking();

        let builder = cx
            .update(|cx| {
                TerminalBuilder::new(
                    None,
                    TerminalMode::interactive(),
                    Shell::System,
                    HashMap::default(),
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    vec![],
                    Duration::ZERO,
                    false,
                    0,
                    cx,
                    Vec::new(),
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        let terminal = cx.new(|cx| builder.subscribe(cx));

        let (event_tx, event_rx) = async_channel::unbounded::<Event>();
        cx.update(|cx| {
            cx.subscribe(&terminal, move |_, e, _| {
                event_tx.send_blocking(e.clone()).unwrap();
            })
        })
        .detach();

        let first_event = event_rx.recv().await.expect("No wakeup event received");

        terminal.update(cx, |terminal, _| {
            terminal.input(b"false\r".to_vec());
        });
        cx.executor().timer(Duration::from_millis(500)).await;
        terminal.update(cx, |terminal, _| {
            terminal.input(b"exit\r".to_vec());
        });

        let mut all_events = vec![first_event];
        while let Ok(new_event) = event_rx.recv().await {
            all_events.push(new_event.clone());
            if new_event == Event::CloseTerminal {
                break;
            }
        }
        assert!(
            all_events.contains(&Event::CloseTerminal),
            "Shell exiting after `false && exit` should close terminal, but got events: {all_events:?}",
        );
    }

    #[gpui::test(iterations = 10)]
    async fn test_terminal_no_exit_on_spawn_failure(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (completion_tx, completion_rx) = async_channel::unbounded();
        let (program, args) = ShellBuilder::new(&Shell::System, false)
            .build(Some("asdasdasdasd".to_owned()), &["@@@@@".to_owned()]);
        let builder = cx
            .update(|cx| {
                TerminalBuilder::new(
                    None,
                    TerminalMode::interactive_with_completion(completion_tx),
                    Shell::WithArguments {
                        program,
                        args,
                        title_override: None,
                    },
                    HashMap::default(),
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    Vec::new(),
                    Duration::ZERO,
                    false,
                    0,
                    cx,
                    Vec::new(),
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        let terminal = cx.new(|cx| builder.subscribe(cx));

        let all_events: Arc<Mutex<Vec<Event>>> = Arc::new(Mutex::new(Vec::new()));
        cx.update({
            let all_events = all_events.clone();
            |cx| {
                cx.subscribe(&terminal, move |_, e, _| {
                    all_events.lock().push(e.clone());
                })
            }
        })
        .detach();
        let completion_check_task = cx.background_spawn(async move {
            // The channel may be closed if the terminal is dropped before sending
            // the completion signal, which can happen with certain task scheduling orders.
            let exit_status = completion_rx.recv().await.ok().flatten();
            if let Some(exit_status) = exit_status {
                assert!(
                    !exit_status.success(),
                    "Wrong shell command should result in a failure"
                );
                #[cfg(target_os = "windows")]
                assert_eq!(exit_status.code(), Some(1));
                #[cfg(not(target_os = "windows"))]
                assert_eq!(exit_status.code(), Some(127)); // code 127 means "command not found" on Unix
            }
        });

        completion_check_task.await;
        cx.executor().timer(Duration::from_millis(500)).await;

        assert!(
            !all_events
                .lock()
                .iter()
                .any(|event| event == &Event::CloseTerminal),
            "Wrong shell command should update the title but not should not close the terminal to show the error message, but got events: {all_events:?}",
        );
    }

    #[test]
    fn test_rgb_for_index() {
        // Test every possible value in the color cube.
        for i in 16..=231 {
            let (r, g, b) = rgb_for_index(i);
            assert_eq!(i, 16 + 36 * r + 6 * g + b);
        }
    }

    #[gpui::test]
    async fn test_set_size_coalesces_pixel_only_changes(cx: &mut TestAppContext) {
        let builder = cx.update(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::Block,
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
        });
        let mut terminal = builder.terminal;

        let base_bounds = TerminalBounds {
            cell_width: Pixels::from(10.),
            line_height: Pixels::from(10.),
            bounds: bounds(
                GpuiPoint::default(),
                size(Pixels::from(100.), Pixels::from(100.)),
            ),
        };

        terminal.set_size(base_bounds);
        terminal.events.clear();
        assert_eq!(terminal.last_content.terminal_bounds, base_bounds);

        // Pixel-only change: height grows by 1px but still the same number of rows/cols.
        let mut pixel_changed = base_bounds;
        pixel_changed.bounds.size.height = Pixels::from(101.);
        terminal.set_size(pixel_changed);
        assert!(terminal.events.is_empty());
        assert_eq!(terminal.last_content.terminal_bounds, pixel_changed);

        // Grid change: height increases enough to add a row.
        let mut grid_changed = base_bounds;
        grid_changed.bounds.size.height = Pixels::from(110.);
        terminal.set_size(grid_changed);
        assert!(matches!(
            terminal.events.back(),
            Some(InternalEvent::Resize(_))
        ));
    }

    #[gpui::test]
    async fn test_write_init_command_after_startup_clears_without_shell_command(
        cx: &mut TestAppContext,
    ) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"startup output\nprompt", cx);
        });

        let wrote = terminal.update(cx, |terminal, cx| {
            terminal.cwd_history.push(CwdHistoryEntry {
                scrollback_position: 42,
                working_directory: PathBuf::from("/stale/cwd"),
            });
            terminal.write_init_command_after_startup(b"agent\r".to_vec(), cx)
        });
        assert!(wrote);
        let (content, cwd_history) = terminal.update(cx, |terminal, _| {
            (terminal.get_content(), terminal.cwd_history.clone())
        });
        assert!(cwd_history.is_empty());
        assert!(
            !content.contains("startup output"),
            "startup output should be cleared internally before writing the init command"
        );
        let input_log = terminal.update(cx, |terminal, _| terminal.take_input_log());
        assert_eq!(input_log, vec![b"agent\r".to_vec()]);
    }

    #[gpui::test]
    async fn test_write_init_command_after_startup_skips_after_keyboard_input(
        cx: &mut TestAppContext,
    ) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        let wrote = terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"startup output\nprompt", cx);
            terminal.input(b"user input".to_vec());
            terminal.write_init_command_after_startup(b"agent\r".to_vec(), cx)
        });
        assert!(!wrote);
        let content = terminal.update(cx, |terminal, _| terminal.get_content());
        assert!(
            content.contains("startup output"),
            "startup output should be left alone when the init command is skipped"
        );
        let input_log = terminal.update(cx, |terminal, _| terminal.take_input_log());
        assert_eq!(input_log, vec![b"user input".to_vec()]);
    }

    #[gpui::test]
    async fn test_write_init_command_after_startup_skips_after_child_exit(cx: &mut TestAppContext) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"shell failed to start\nprompt", cx);
            #[cfg(unix)]
            let exit_status =
                <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(1 << 8);
            #[cfg(windows)]
            let exit_status = <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(1);
            terminal.register_process_exit(Some(exit_status), cx);
        });

        let wrote = terminal.update(cx, |terminal, cx| {
            terminal.write_init_command_after_startup(b"agent\r".to_vec(), cx)
        });
        assert!(!wrote);
        let content = terminal.update(cx, |terminal, _| terminal.get_content());
        assert!(
            content.contains("shell failed to start"),
            "startup failure output should be preserved when the init command is skipped"
        );
        let input_log = terminal.update(cx, |terminal, _| terminal.take_input_log());
        assert!(
            input_log.is_empty(),
            "init command should not be written after the child has exited, got {input_log:?}"
        );
    }

    #[gpui::test]
    async fn test_write_output_converts_lf_to_crlf(cx: &mut TestAppContext) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        // Test simple LF conversion
        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"line1\nline2\n", cx);
        });

        // Get the content by directly accessing the term
        let content = terminal.update(cx, |terminal, _cx| {
            let term = terminal.term.lock_unfair();
            make_content(&term, &terminal.last_content)
        });

        // If LF is properly converted to CRLF, each line should start at column 0
        // The diagonal staircase bug would cause increasing column positions

        // Get the cells and check that lines start at column 0
        let cells = &content.cells;
        let mut line1_col0 = false;
        let mut line2_col0 = false;

        for cell in cells {
            if cell.character() == 'l' && cell.point.column == 0 {
                if cell.point.line == 0 && !line1_col0 {
                    line1_col0 = true;
                } else if cell.point.line == 1 && !line2_col0 {
                    line2_col0 = true;
                }
            }
        }

        assert!(line1_col0, "First line should start at column 0");
        assert!(line2_col0, "Second line should start at column 0");
    }

    #[gpui::test]
    async fn test_write_output_preserves_existing_crlf(cx: &mut TestAppContext) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        // Test that existing CRLF doesn't get doubled
        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"line1\r\nline2\r\n", cx);
        });

        // Get the content by directly accessing the term
        let content = terminal.update(cx, |terminal, _cx| {
            let term = terminal.term.lock_unfair();
            make_content(&term, &terminal.last_content)
        });

        let cells = &content.cells;

        // Check that both lines start at column 0
        let mut found_lines_at_column_0 = 0;
        for cell in cells {
            if cell.character() == 'l' && cell.point.column == 0 {
                found_lines_at_column_0 += 1;
            }
        }

        assert!(
            found_lines_at_column_0 >= 2,
            "Both lines should start at column 0"
        );
    }

    #[gpui::test]
    async fn test_write_output_preserves_bare_cr(cx: &mut TestAppContext) {
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        // Test that bare CR (without LF) is preserved
        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"hello\rworld", cx);
        });

        // Get the content by directly accessing the term
        let content = terminal.update(cx, |terminal, _cx| {
            let term = terminal.term.lock_unfair();
            make_content(&term, &terminal.last_content)
        });

        let cells = &content.cells;

        // Check that we have "world" at the beginning of the line
        let mut text = String::new();
        for cell in cells.iter().take(5) {
            if cell.point.line == 0 {
                text.push(cell.character());
            }
        }

        assert!(
            text.starts_with("world"),
            "Bare CR should allow overwriting: got '{}'",
            text
        );
    }

    fn display_only_terminal(cx: &mut TestAppContext) -> Entity<Terminal> {
        cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        })
    }

    fn raw_content(chunks: &[&[u8]], cx: &mut TestAppContext) -> Content {
        let terminal = display_only_terminal(cx);
        for chunk in chunks {
            terminal.update(cx, |terminal, cx| terminal.write_raw_output(chunk, cx));
        }
        terminal.read_with(cx, |terminal, _| {
            let term = terminal.term.lock_unfair();
            make_content(&term, &terminal.last_content)
        })
    }

    #[gpui::test]
    async fn test_replace_display_output_rebuilds_screen_and_accepts_appends(
        cx: &mut TestAppContext,
    ) {
        let bounds = TerminalBounds::new(
            px(20.),
            px(10.),
            bounds(point(px(0.), px(0.)), size(px(300.), px(160.))),
        );
        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only_with_bounds(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
                bounds,
            )
            .subscribe(cx)
        });
        let entity_id = terminal.entity_id();
        terminal.update(cx, |terminal, cx| {
            terminal.write_raw_output(b"old history\r\n\x1b[?1049h\x1b[Hold alternate", cx);
            {
                let mut term = terminal.term.lock();
                alacritty::set_selection(
                    &mut term,
                    Some(&Selection::simple_range(Range::new(
                        Point::new(0, 0),
                        Point::new(0, 2),
                    ))),
                );
                terminal.last_content = make_content(&term, &terminal.last_content);
            }
            assert_eq!(terminal.selection_text().as_deref(), Some("old"));
            terminal.events.push_back(InternalEvent::Copy(None));
            terminal
                .events
                .push_back(InternalEvent::ScrollToPoint(Point::new(0, 0)));
            terminal
                .matches
                .push(Range::new(Point::new(0, 0), Point::new(0, 3)));
            terminal
                .replace_display_output(b"new", cx)
                .expect("replace");
            terminal.write_raw_output(b" content", cx);
        });
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.get_content().trim(), "new content");
            assert_eq!(terminal.last_content.terminal_bounds, bounds);
            assert_eq!(terminal.viewport_lines(), bounds.num_lines());
            assert!(terminal.matches.is_empty());
            assert!(terminal.selection_text().is_none());
            assert!(terminal.events.is_empty());
            assert!(
                !terminal
                    .term
                    .lock_unfair()
                    .mode()
                    .contains(alacritty_terminal::term::TermMode::ALT_SCREEN)
            );
        });
        assert_eq!(terminal.entity_id(), entity_id);
    }

    #[gpui::test]
    async fn test_replace_display_output_discards_superseded_resizes(cx: &mut TestAppContext) {
        let (terminal, cx) = init_terminal_test_with_window(cx, b"");
        terminal.update_in(cx, |terminal, window, cx| {
            let wide = TerminalBounds::new(
                px(20.),
                px(10.),
                bounds(point(px(0.), px(0.)), size(px(400.), px(160.))),
            );
            let narrow = TerminalBounds::new(
                px(20.),
                px(10.),
                bounds(point(px(0.), px(0.)), size(px(50.), px(160.))),
            );
            terminal.set_size(wide);
            terminal.sync(window, cx);
            terminal.set_size(narrow);
            terminal.scroll_up_by(1);
            terminal.set_size(wide);
            terminal
                .replace_display_output(b"\x1b[?1049habcdefghijklmnop", cx)
                .expect("snapshot at latest dimensions");
            assert_eq!(terminal.get_content().trim(), "abcdefghijklmnop");
            terminal.sync(window, cx);
            assert_eq!(terminal.get_content().trim(), "abcdefghijklmnop");
            assert_eq!(terminal.last_content.terminal_bounds, wide);
        });
    }

    #[gpui::test]
    async fn test_replace_display_output_resets_parser_and_queued_title(cx: &mut TestAppContext) {
        let terminal = display_only_terminal(cx);
        terminal.update(cx, |terminal, cx| {
            terminal.write_raw_output(b"\x1b]0;stale\x07\x1b[", cx);
            terminal
                .replace_display_output(b"fresh", cx)
                .expect("replace");
            terminal.write_raw_output(b"!", cx);
        });
        cx.run_until_parked();
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.get_content().trim(), "fresh!");
            assert!(terminal.breadcrumb_text.is_empty());
        });
        terminal.update(cx, |terminal, cx| {
            terminal.write_raw_output(b"\xc3", cx);
            terminal.replace_display_output(b"", cx).expect("clear");
            terminal.write_raw_output(b"\x1b]0;current\x07ok", cx);
        });
        cx.run_until_parked();
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.get_content().trim(), "ok");
            assert_eq!(terminal.breadcrumb_text, "current");
        });
    }

    #[gpui::test]
    async fn test_write_raw_output_preserves_line_control_semantics(cx: &mut TestAppContext) {
        let bytes = b"a\nb\rc\r\nd";
        let raw = raw_content(&[bytes], cx);

        let normalized_terminal = display_only_terminal(cx);
        normalized_terminal.update(cx, |terminal, cx| terminal.write_output(bytes, cx));
        let normalized = normalized_terminal.read_with(cx, |terminal, _| {
            let term = terminal.term.lock_unfair();
            make_content(&term, &terminal.last_content)
        });

        let raw_cells = raw
            .cells
            .iter()
            .map(|cell| (cell.point.line, cell.point.column, cell.character()))
            .collect::<Vec<_>>();
        let normalized_cells = normalized
            .cells
            .iter()
            .map(|cell| (cell.point.line, cell.point.column, cell.character()))
            .collect::<Vec<_>>();

        assert!(raw_cells.contains(&(0, 0, 'a')));
        assert!(raw_cells.contains(&(1, 0, 'c')));
        assert!(raw_cells.contains(&(1, 1, 'b')));
        assert!(raw_cells.contains(&(2, 0, 'd')));
        assert!(!normalized_cells.contains(&(1, 1, 'b')));
        assert!(normalized_cells.contains(&(1, 0, 'c')));
        assert!(normalized_cells.contains(&(2, 0, 'd')));
        assert_eq!(raw.cursor.point, Point::new(2, 1));
        assert_eq!(normalized.cursor.point, Point::new(2, 1));
    }

    #[gpui::test]
    async fn test_write_raw_output_is_independent_of_chunk_boundaries(cx: &mut TestAppContext) {
        let bytes = b"A\nB\rC\r\n\x1b[31mR\xc3\xa9\x1b[0m\x1b[2;6HX";
        let whole = raw_content(&[bytes], cx);
        let cells = |content: &Content| {
            content
                .cells
                .iter()
                .map(|cell| (cell.point, cell.cell.clone()))
                .collect::<Vec<_>>()
        };
        let whole_cells = cells(&whole);
        let whole_cursor = whole.cursor.point;

        let red_r = whole
            .cells
            .iter()
            .find(|cell| cell.character() == 'R')
            .expect("raw output should contain the styled R");
        assert_eq!(red_r.point, Point::new(2, 0));
        assert_eq!(red_r.foreground(), Color::Named(NamedColor::Red));
        let accented = whole
            .cells
            .iter()
            .find(|cell| cell.character() == 'é')
            .expect("raw output should contain the complete UTF-8 character");
        assert_eq!(accented.point, Point::new(2, 1));
        assert_eq!(accented.foreground(), Color::Named(NamedColor::Red));
        let positioned = whole
            .cells
            .iter()
            .find(|cell| cell.point == Point::new(1, 5))
            .expect("cursor movement should position X");
        assert_eq!(positioned.character(), 'X');
        assert_eq!(
            positioned.foreground(),
            Color::Named(NamedColor::Foreground)
        );
        assert_eq!(
            positioned.background(),
            Color::Named(NamedColor::Background)
        );
        assert_eq!(whole_cursor, Point::new(1, 6));

        for split in 0..=bytes.len() {
            let (first, second) = bytes.split_at(split);
            let split_content = raw_content(&[b"", first, b"", second, b""], cx);
            assert_eq!(
                cells(&split_content),
                whole_cells,
                "two-part split at byte {split}"
            );
            assert_eq!(
                split_content.cursor.point, whole_cursor,
                "two-part cursor at byte {split}"
            );
        }

        let byte_chunks = bytes
            .iter()
            .map(std::slice::from_ref)
            .chain(std::iter::once(&[][..]))
            .collect::<Vec<_>>();
        let bytewise = raw_content(&byte_chunks, cx);
        assert_eq!(cells(&bytewise), whole_cells);
        assert_eq!(bytewise.cursor.point, whole_cursor);
    }

    #[gpui::test]
    async fn test_display_only_write_output_ignores_osc52(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.write_to_clipboard(ClipboardItem::new_string("original".to_string()));
        });

        let terminal = cx.new(|cx| {
            TerminalBuilder::new_display_only(
                SettingsCursorShape::default(),
                AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });

        for write_output in [Terminal::write_output, Terminal::write_raw_output] {
            terminal.update(cx, |terminal, cx| {
                write_output(terminal, b"\x1b]52;c;b3ZlcndyaXR0ZW4=\x07", cx);
            });
            cx.run_until_parked();

            let clipboard_text =
                cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
            assert_eq!(clipboard_text.as_deref(), Some("original"));
        }
    }

    mod hyperlinks {
        use super::{
            init_terminal_test, init_terminal_test_with_window, left_mouse_down_at,
            left_mouse_up_at,
        };
        use crate::*;
        use gpui::{
            Context, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
            Pixels, Subscription, TestAppContext, VisualContext, VisualTestContext, point,
        };
        use std::ops::RangeInclusive;
        use util::default;

        fn ctrl_mouse_down_at(
            terminal: &mut Terminal,
            position: GpuiPoint<Pixels>,
            cx: &mut Context<Terminal>,
        ) {
            let mouse_down = MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::secondary_key(),
                click_count: 1,
                first_mouse: true,
            };
            terminal.mouse_down(&mouse_down, MouseInputMode::ReportToTerminal, cx);
        }

        fn ctrl_mouse_drag_to(
            terminal: &mut Terminal,
            position: GpuiPoint<Pixels>,
            cx: &mut Context<Terminal>,
        ) {
            let terminal_bounds = terminal.last_content.terminal_bounds.bounds;
            let drag_event = MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::secondary_key(),
            };
            terminal.mouse_drag(&drag_event, terminal_bounds, cx);
        }

        fn ctrl_mouse_up_at(
            terminal: &mut Terminal,
            position: GpuiPoint<Pixels>,
            cx: &mut Context<Terminal>,
        ) {
            let mouse_up = MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::secondary_key(),
                click_count: 1,
            };
            terminal.mouse_up(&mouse_up, cx);
        }

        macro_rules! any_event_matches {
            ($terminal:ident, $event:pat) => {
                $terminal.events.iter().any(|event| matches!(event, $event))
            };
        }

        #[gpui::test]
        async fn test_ctrl_click_same_position(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, cx| {
                let click_position = point(px(80.0), px(10.0));
                ctrl_mouse_down_at(terminal, click_position, cx);
                ctrl_mouse_up_at(terminal, click_position, cx);

                assert!(
                    any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, true)),
                    "Should have ProcessHyperlink event when ctrl+clicking on same hyperlink position"
                );
            });
        }

        #[gpui::test]
        async fn test_hyperlink_ctrl_click_same_position_in_mouse_mode(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, cx| {
            terminal.last_content.mode = Modes::MOUSE_MODE;

            let click_position = point(px(80.0), px(10.0));
            ctrl_mouse_down_at(terminal, click_position, cx);
            ctrl_mouse_up_at(terminal, click_position, cx);

            assert!(
                any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, true)),
                "Should have ProcessHyperlink event when ctrl+clicking on same hyperlink position in mouse mode"
            );
            assert!(
                terminal.take_pty_write_log().is_empty(),
                "a consumed link click must not be reported to the PTY"
            );
        });
        }

        #[gpui::test]
        async fn test_local_selection_activates_hyperlink_in_mouse_mode(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, cx| {
                terminal.last_content.mode = Modes::MOUSE_MODE;
                let position = point(px(80.0), px(10.0));
                let mouse_down = MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::secondary_key(),
                    click_count: 1,
                    first_mouse: true,
                };
                let mouse_up = MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::secondary_key(),
                    click_count: 1,
                };

                terminal.mouse_down(&mouse_down, MouseInputMode::LocalSelection, cx);
                terminal.mouse_up(&mouse_up, cx);

                assert!(any_event_matches!(
                    terminal,
                    InternalEvent::ProcessHyperlink(_, true)
                ));
                assert!(terminal.take_pty_write_log().is_empty());
            });
        }

        #[gpui::test]
        async fn test_hyperlink_ctrl_click_mismatch_in_mouse_mode_consumes_gesture(
            cx: &mut TestAppContext,
        ) {
            let terminal = init_terminal_test(
                cx,
                b"Visit https://zed.dev/ for more\r\nThis is another line\r\n",
            );

            terminal.update(cx, |terminal, cx| {
            terminal.last_content.mode = Modes::MOUSE_MODE;
            terminal.take_pty_write_log();

            let down_position = point(px(80.0), px(10.0));
            let up_position = point(px(10.0), px(30.0));

            ctrl_mouse_down_at(terminal, down_position, cx);
            terminal.mouse_move(
                &MouseMoveEvent {
                    position: up_position,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::secondary_key(),
                },
                MouseInputMode::ReportToTerminal,
                cx,
            );
            ctrl_mouse_up_at(terminal, up_position, cx);

            assert!(
                !any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, _)),
                "Should NOT open a link when press and release land on different hyperlinks"
            );
            let pty_writes = terminal.take_pty_write_log();
            assert!(
                pty_writes.is_empty(),
                "a captured press must consume the whole gesture, but reports leaked to the PTY: {pty_writes:?}"
            );
        });
        }

        #[gpui::test]
        async fn test_plain_click_on_hyperlink_in_mouse_mode_is_reported(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, cx| {
                terminal.last_content.mode = Modes::MOUSE_MODE;
                terminal.take_pty_write_log();

                let click_position = point(px(80.0), px(10.0));
                left_mouse_down_at(terminal, click_position, cx);
                left_mouse_up_at(terminal, click_position, cx);

                assert!(
                    !any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, _)),
                    "a plain click must not open a link"
                );
                let pty_writes = terminal.take_pty_write_log();
                assert_eq!(
                    pty_writes.len(),
                    2,
                    "expected press and release reports, got {pty_writes:?}"
                );
            });
        }

        #[gpui::test]
        async fn test_ctrl_click_on_non_hyperlink_in_mouse_mode_is_reported(
            cx: &mut TestAppContext,
        ) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, cx| {
                terminal.last_content.mode = Modes::MOUSE_MODE;
                terminal.take_pty_write_log();

                // Past the end of the line: nothing link-like under the cursor.
                let click_position = point(px(370.0), px(10.0));
                ctrl_mouse_down_at(terminal, click_position, cx);
                ctrl_mouse_up_at(terminal, click_position, cx);

                assert!(
                    !any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, _)),
                    "a secondary click off a link must not open anything"
                );
                let pty_writes = terminal.take_pty_write_log();
                assert_eq!(
                    pty_writes.len(),
                    2,
                    "expected press and release reports, got {pty_writes:?}"
                );
            });
        }

        #[gpui::test]
        async fn test_ctrl_click_in_mouse_mode_forwards_when_setting_disabled(
            cx: &mut TestAppContext,
        ) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            cx.update_global(|store: &mut settings::SettingsStore, cx| {
                store.update_user_settings(cx, |settings| {
                    settings
                        .terminal
                        .get_or_insert_default()
                        .open_links_in_mouse_mode = Some(false);
                });
            });

            terminal.update(cx, |terminal, cx| {
                terminal.last_content.mode = Modes::MOUSE_MODE;

                let click_position = point(px(80.0), px(10.0));
                ctrl_mouse_down_at(terminal, click_position, cx);
                ctrl_mouse_up_at(terminal, click_position, cx);

                assert!(
                    !any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, _)),
                    "with the setting disabled, ctrl+click must not open links in mouse mode"
                );
                let pty_writes = terminal.take_pty_write_log();
                assert_eq!(
                    pty_writes.len(),
                    2,
                    "expected press and release reports, got {pty_writes:?}"
                );
            });
        }

        #[gpui::test]
        async fn test_hyperlink_ctrl_click_drag_outside_bounds(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(
                cx,
                b"Visit https://zed.dev/ for more\r\nThis is another line\r\n",
            );

            terminal.update(cx, |terminal, cx| {
                let down_position = point(px(80.0), px(10.0));
                let up_position = point(px(10.0), px(50.0));

                ctrl_mouse_down_at(terminal, down_position, cx);
                ctrl_mouse_drag_to(terminal, up_position, cx);
                ctrl_mouse_up_at(terminal, up_position, cx);

                assert!(
                    !any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, _)),
                    "Should NOT have ProcessHyperlink event when dragging outside the hyperlink"
                );
            });
        }

        #[gpui::test]
        async fn test_ctrl_click_drag_within_bounds(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, cx| {
                let down_position = point(px(70.0), px(10.0));
                let up_position = point(px(130.0), px(10.0));

                ctrl_mouse_down_at(terminal, down_position, cx);
                ctrl_mouse_drag_to(terminal, up_position, cx);
                ctrl_mouse_up_at(terminal, up_position, cx);

                assert!(
                    any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, true)),
                    "Should have ProcessHyperlink event when dragging within hyperlink bounds"
                );
            });
        }

        #[gpui::test]
        async fn test_plain_click_on_osc8_hyperlink_does_not_open(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(
                cx,
                b"\x1b]8;;https://example.com/pull/12\x1b\\PR 12\x1b]8;;\x1b\\\r\n",
            );

            terminal.update(cx, |terminal, cx| {
                let click_position = point(px(2.5), px(2.5));
                left_mouse_down_at(terminal, click_position, cx);
                left_mouse_up_at(terminal, click_position, cx);

                assert!(
                    !any_event_matches!(terminal, InternalEvent::ProcessHyperlink(_, true)),
                    "a plain click must not process an OSC 8 hyperlink"
                );
                assert!(
                    !any_event_matches!(terminal, InternalEvent::FindHyperlink(_, true)),
                    "a plain click must not search for a hyperlink to open"
                );
            });

            cx.run_until_parked();
            assert_eq!(cx.opened_url(), None);
        }

        #[gpui::test]
        async fn test_ctrl_click_on_osc8_hyperlink_processes_url(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(
                cx,
                b"\x1b]8;;https://example.com/pull/12\x1b\\PR 12\x1b]8;;\x1b\\\r\n",
            );

            terminal.update(cx, |terminal, cx| {
                let click_position = point(px(2.5), px(2.5));
                ctrl_mouse_down_at(terminal, click_position, cx);
                ctrl_mouse_up_at(terminal, click_position, cx);

                let hyperlink = terminal
                    .events
                    .iter()
                    .find_map(|event| match event {
                        InternalEvent::ProcessHyperlink(hyperlink, true) => Some(hyperlink),
                        _ => None,
                    })
                    .expect("ctrl+click on an OSC 8 hyperlink should process it");
                assert_eq!(hyperlink.text.as_str(), "https://example.com/pull/12");
            });
        }

        #[gpui::test]
        async fn test_link_at_position_returns_osc8_url(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(
                cx,
                b"\x1b]8;;https://example.com/pull/12\x1b\\PR 12\x1b]8;;\x1b\\\r\n",
            );

            terminal.update(cx, |terminal, _| {
                assert_eq!(
                    terminal.link_at_position(point(px(2.5), px(2.5))),
                    Some("https://example.com/pull/12".to_string())
                );
            });
        }

        #[gpui::test]
        async fn test_link_at_position_returns_plain_url(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(cx, b"Visit https://zed.dev/ for more\r\n");

            terminal.update(cx, |terminal, _| {
                assert_eq!(
                    terminal.link_at_position(point(px(80.0), px(10.0))),
                    Some("https://zed.dev/".to_string())
                );
            });
        }

        #[gpui::test]
        async fn test_link_at_position_returns_osc8_file_path(cx: &mut TestAppContext) {
            let terminal = init_terminal_test(
                cx,
                b"\x1b]8;;file:///tmp/a%20b.rs\x1b\\a.rs\x1b]8;;\x1b\\\r\n",
            );

            terminal.update(cx, |terminal, _| {
                assert_eq!(
                    terminal.link_at_position(point(px(2.5), px(2.5))),
                    Some("/tmp/a b.rs".to_string())
                );
            });
        }

        #[gpui::test]
        async fn test_link_at_position_returns_none_for_plain_word_and_outside_bounds(
            cx: &mut TestAppContext,
        ) {
            let terminal = init_terminal_test(cx, b"plain word\r\n");

            terminal.update(cx, |terminal, _| {
                assert_eq!(terminal.link_at_position(point(px(15.0), px(2.5))), None);
                assert_eq!(terminal.link_at_position(point(px(-10.0), px(2.5))), None);
            });
        }

        impl<T: AsRef<str>> From<(T, RangeInclusive<(i32, usize)>, usize)> for HoveredWord {
            fn from(value: (T, RangeInclusive<(i32, usize)>, usize)) -> Self {
                let match_start = Point::new(value.1.start().0, value.1.start().1);
                let match_end = Point::new(value.1.end().0, value.1.end().1);
                Self {
                    word: value.0.as_ref().to_string(),
                    word_match: Range::new(match_start, match_end),
                    id: value.2,
                }
            }
        }

        trait WithLineAndId {
            fn with_line(&self, line: i32) -> Self;
            fn with_id(&self, id: usize) -> Self;
            fn with_line_and_id(&self, line: i32, id: usize) -> Self;
        }

        impl WithLineAndId for HoveredWord {
            fn with_line(&self, line: i32) -> Self {
                Self::from((
                    self.word.clone(),
                    (line, self.word_match.start().column)..=(line, self.word_match.end().column),
                    self.id,
                ))
            }

            fn with_id(&self, id: usize) -> Self {
                Self {
                    word: self.word.clone(),
                    word_match: self.word_match,
                    id,
                }
            }

            fn with_line_and_id(&self, line: i32, id: usize) -> Self {
                Self::from((
                    self.word.clone(),
                    (line, self.word_match.start().column)..=(line, self.word_match.end().column),
                    id,
                ))
            }
        }

        struct HyperlinkVisualTestContext<'a, 'b> {
            terminal: &'a mut Terminal,
            window: &'a mut Window,
            cx: &'a mut Context<'b, Terminal>,
        }

        impl<'a, 'b> HyperlinkVisualTestContext<'a, 'b> {
            fn new(
                terminal: &'a mut Terminal,
                window: &'a mut Window,
                cx: &'a mut Context<'b, Terminal>,
            ) -> Self {
                Self {
                    terminal,
                    window,
                    cx,
                }
            }

            #[track_caller]
            fn assert_visible_lines_match(
                &self,
                expected_lines: impl IntoIterator<Item = &'static str>,
            ) {
                fn visible_lines(terminal: &Terminal) -> Vec<String> {
                    terminal.with_renderable_cells(|cells| {
                        let mut text_lines = Vec::new();
                        let linegroups = cells.into_iter().chunk_by(|cell| cell.point.line);
                        for (_, (_, line)) in linegroups.into_iter().enumerate() {
                            let mut previous_cell_had_extras = false;
                            let mut text = String::new();
                            for IndexedCell { cell, .. } in line {
                                // Skip wide character spacers - they're just placeholders for the second cell of wide characters
                                if cell.is_wide_char_spacer() {
                                    continue;
                                }

                                // Skip spaces that follow cells with extras (emoji variation sequences)
                                if cell.character() == ' ' && previous_cell_had_extras {
                                    previous_cell_had_extras = false;
                                    continue;
                                }
                                // Update tracking for next iteration
                                previous_cell_had_extras =
                                    matches!(cell.zerowidth(), Some(chars) if !chars.is_empty());

                                text.push(cell.character());
                            }

                            text_lines.push(text.trim_end().to_string());
                        }

                        text_lines
                    })
                }

                let lines = visible_lines(self.terminal);
                let mut expected_lines = expected_lines.into_iter();
                for (line, text) in lines.into_iter().enumerate() {
                    let Some(expected_text) = expected_lines.next() else {
                        // More actual lines than expected lines, ignore
                        return;
                    };
                    assert_eq!(text, expected_text, "Mismatched text at line {line}");
                }

                assert!(expected_lines.next().is_none(), "Extra expected lines")
            }

            #[track_caller]
            fn assert_display_offset(&self, expected_display_offset: usize) {
                assert_eq!(
                    self.terminal.last_content().display_offset,
                    expected_display_offset,
                    "Mismatched display offset"
                );
            }

            #[track_caller]
            fn assert_hovered_word(&self, expected_hovered_word: Option<&HoveredWord>) {
                assert_eq!(
                    self.terminal.last_content().last_hovered_word.as_ref(),
                    expected_hovered_word,
                    "Mismatched hovered word"
                );
            }

            fn ctrl_mouse_move_to(&mut self, position: GpuiPoint<Pixels>) {
                let modifiers = Modifiers::secondary_key();
                let move_event = MouseMoveEvent {
                    position,
                    modifiers,
                    ..default()
                };
                self.window.simulate_mouse_move(position, self.cx);
                self.unthrottle();
                self.terminal
                    .mouse_move(&move_event, MouseInputMode::ReportToTerminal, self.cx);
            }

            fn try_modifiers_change(&mut self, modifiers: Modifiers) {
                self.window.set_modifiers(modifiers);
                self.unthrottle();
                self.terminal
                    .try_modifiers_change(&modifiers, self.window, self.cx);
            }

            fn write_output_lines(&mut self, output: &str, repeat: usize) {
                for _ in 0..repeat {
                    self.terminal.write_output(output.as_bytes(), self.cx);
                    self.terminal.write_output(b"\n", self.cx);
                }
            }

            fn scroll_up_by_and_sync(&mut self, lines: usize) {
                self.terminal.scroll_up_by(lines);
                self.sync();
            }

            fn set_size_and_sync(&mut self, new_bounds: TerminalBounds) {
                self.terminal.set_size(new_bounds);
                self.sync();
            }

            fn sync(&mut self) {
                self.unthrottle();
                self.terminal.sync(self.window, self.cx);
            }

            fn unthrottle(&mut self) {
                // Suppress hyperlink throttling for testing
                self.terminal.suppress_hyperlink_throttle_once = true;
            }

            fn set_window_secondary_key(&mut self) {
                self.window.set_modifiers(Modifiers::secondary_key());
            }

            fn clear_window_secondary_key(&mut self) {
                self.window.set_modifiers(default());
            }
        }

        struct TestView {
            wakeups: usize,
            notifies: usize,
            _terminal_subscriptions: Vec<Subscription>,
        }

        impl TestView {
            fn new(
                terminal: &Entity<Terminal>,
                window: &mut Window,
                cx: &mut Context<Self>,
            ) -> Self {
                Self {
                    wakeups: 0,
                    notifies: 0,
                    _terminal_subscriptions: Self::subscribe_for_terminal_events(
                        terminal, window, cx,
                    ),
                }
            }

            fn subscribe_for_terminal_events(
                terminal: &Entity<Terminal>,
                window: &mut Window,
                cx: &mut Context<TestView>,
            ) -> Vec<Subscription> {
                let terminal_subscription =
                    cx.observe_in(terminal, window, |test_view, terminal, window, cx| {
                        test_view.notifies += 1;
                        cx.update_entity(&terminal, |terminal, cx| {
                            terminal.suppress_hyperlink_throttle_once = true;
                            terminal.sync(window, cx)
                        })
                    });
                let terminal_events_subscription = cx.subscribe_in(
                    terminal,
                    window,
                    |test_view, terminal, event, window, cx| match event {
                        Event::Wakeup => {
                            test_view.wakeups += 1;
                            cx.update_entity(terminal, |terminal, cx| {
                                terminal.suppress_hyperlink_throttle_once = true;
                                terminal.sync(window, cx)
                            })
                        }
                        _ => {}
                    },
                );
                vec![terminal_subscription, terminal_events_subscription]
            }
        }

        struct Wakeups(usize);
        struct Notifies(usize);
        struct Expected(Wakeups, Notifies);

        #[track_caller]
        fn assert_wakeups_and_notifies(
            Expected(Wakeups(wakeups), Notifies(notifies)): Expected,
            test_view: &Entity<TestView>,
            cx: &mut VisualTestContext,
        ) {
            let (actual_wakeups, actual_notifies) = cx.update_entity(&test_view, |test_view, _| {
                (
                    std::mem::take(&mut test_view.wakeups),
                    std::mem::take(&mut test_view.notifies),
                )
            });
            assert_eq!(actual_wakeups, wakeups, "Mismatched wakeups");
            assert_eq!(actual_notifies, notifies, "Mismatced notifies");
        }

        struct TestEntities {
            terminal: Entity<Terminal>,
            test_view: Entity<TestView>,
        }

        impl TestEntities {
            fn new(terminal: &Entity<Terminal>, test_view: &Entity<TestView>) -> Self {
                Self {
                    terminal: terminal.clone(),
                    test_view: test_view.clone(),
                }
            }
        }

        #[track_caller]
        fn update_test_entities(
            TestEntities {
                terminal,
                test_view,
            }: &TestEntities,
            cx: &mut VisualTestContext,
            update: impl FnOnce(&mut HyperlinkVisualTestContext) -> Option<Expected>,
        ) {
            let expected = cx.update_window_entity(terminal, |terminal, window, cx| {
                update(&mut HyperlinkVisualTestContext::new(terminal, window, cx))
            });
            cx.run_until_parked();
            if let Some(expected) = expected {
                assert_wakeups_and_notifies(expected, test_view, cx)
            }
        }

        async fn init_ctrl_hover_hyperlink_test_with_window(
            cx: &mut TestAppContext,
        ) -> (TestEntities, HoveredWord, &mut VisualTestContext) {
            let (terminal, cx) = init_terminal_test_with_window(cx, b"");
            let test_view = cx.new_window_entity(|window, cx| TestView::new(&terminal, window, cx));
            let test_entities = TestEntities::new(&terminal, &test_view);
            let expected_hovered_word: HoveredWord = (ZED_DEV_STR, (0, 6)..=(0, 21), 0).into();
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                // Set initial expected hovered word
                cx.write_output_lines(OUTPUT_ZED_DEV, 1);
                Some(Expected(Wakeups(2), Notifies(0)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.assert_display_offset(0);
                cx.assert_visible_lines_match(vec![OUTPUT_ZED_DEV]);
                cx.set_window_secondary_key();
                cx.ctrl_mouse_move_to(ZED_DEV_PT);
                Some(Expected(Wakeups(0), Notifies(2)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.assert_hovered_word(Some(&expected_hovered_word));
                None
            });
            (test_entities, expected_hovered_word, cx)
        }

        const OUTPUT_ZED_DEV: &str = "Visit https://zed.dev/ for more";
        const OUTPUT_NONE: &str = "None";
        const ZED_DEV_STR: &str = "https://zed.dev/";
        const ZED_DEV_PT: GpuiPoint<Pixels> = point(px(30.0), px(2.5));

        #[gpui::test]
        async fn test_ctrl_hover_with_changing_content(cx: &mut TestAppContext) {
            let (test_entities, mut expected_hovered_word, cx) =
                init_ctrl_hover_hyperlink_test_with_window(cx).await;
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.write_output_lines(OUTPUT_ZED_DEV, 1);
                Some(Expected(Wakeups(2), Notifies(0)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.assert_display_offset(0);
                cx.assert_visible_lines_match(vec![OUTPUT_ZED_DEV, OUTPUT_ZED_DEV]);
                // Existing hovered_word IS reused when viewport is static
                cx.assert_hovered_word(Some(&expected_hovered_word));
                cx.write_output_lines(OUTPUT_ZED_DEV, 8);
                // Explicitly sync here, because the next sync will emit a wake up, which will
                // trigger another sync, and we need to check in-between them.
                cx.sync();
                cx.assert_display_offset(0);
                cx.assert_visible_lines_match(vec![
                    OUTPUT_ZED_DEV,
                    OUTPUT_ZED_DEV,
                    OUTPUT_ZED_DEV,
                    OUTPUT_ZED_DEV,
                    OUTPUT_ZED_DEV,
                ]);
                // Existing hovered_word IS NOT reused when viewport is changing (total lines changed,
                // but display offset did not have a corresponding change)
                cx.assert_hovered_word(None);
                // NOTE: 16 of these wakeups are from write_output() (2x8). The 17th is the important
                // one we are testing that comes from sync() and results in the hovered word being
                // set again, which we asserted below.
                Some(Expected(Wakeups(17), Notifies(1)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.clear_window_secondary_key();
                // ...AND new hovered_word is set if secondary was held.
                expected_hovered_word = expected_hovered_word.with_id(expected_hovered_word.id + 1);
                cx.assert_hovered_word(Some(&expected_hovered_word));
                cx.set_window_secondary_key();
                for _ in 0..5 {
                    cx.write_output_lines(OUTPUT_ZED_DEV, 1);
                    cx.write_output_lines(OUTPUT_NONE, 1);
                }
                Some(Expected(Wakeups(21), Notifies(1)))
            });
            for _ in 0..5 {
                update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                    // Should not have a hovered word from previous iteration
                    cx.assert_hovered_word(None);
                    cx.write_output_lines(OUTPUT_ZED_DEV, 1);
                    // Explicitly sync here, because the next sync will emit a wake up, which will
                    // trigger another sync, and we need to check in-between them.
                    cx.sync();
                    cx.assert_hovered_word(None);
                    None
                });
                update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                    expected_hovered_word =
                        expected_hovered_word.with_id(expected_hovered_word.id + 1);
                    cx.assert_hovered_word(Some(&expected_hovered_word));
                    cx.write_output_lines(OUTPUT_NONE, 1);
                    // Explicitly sync here, because the next sync will emit a wake up, which will
                    // trigger another sync, and we need to check in-between them.
                    cx.sync();
                    cx.assert_hovered_word(None);
                    None
                });
            }
            assert_wakeups_and_notifies(
                Expected(Wakeups(30), Notifies(10)),
                &test_entities.test_view,
                cx,
            );
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.scroll_up_by_and_sync(3);
                // Existing hovered word IS NOT reused when scrolling
                cx.assert_hovered_word(None);
                cx.ctrl_mouse_move_to(ZED_DEV_PT);
                Some(Expected(Wakeups(0), Notifies(2)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.assert_display_offset(3);
                cx.assert_visible_lines_match(vec![
                    OUTPUT_ZED_DEV,
                    OUTPUT_NONE,
                    OUTPUT_ZED_DEV,
                    OUTPUT_NONE,
                    OUTPUT_ZED_DEV,
                    OUTPUT_NONE,
                ]);
                None
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                expected_hovered_word =
                    expected_hovered_word.with_line_and_id(-3, expected_hovered_word.id + 2);
                cx.assert_hovered_word(Some(&expected_hovered_word));
                // Use an odd number of lines so the previous grid coordinate contains
                // OUTPUT_NONE after the scrollback coordinates shift.
                cx.write_output_lines(OUTPUT_ZED_DEV, 1);
                // All wakeups here are from write_output()
                Some(Expected(Wakeups(2), Notifies(0)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.assert_display_offset(4);
                cx.assert_visible_lines_match(vec![
                    OUTPUT_ZED_DEV,
                    OUTPUT_NONE,
                    OUTPUT_ZED_DEV,
                    OUTPUT_NONE,
                    OUTPUT_ZED_DEV,
                    OUTPUT_NONE,
                ]);
                // Existing hovered word IS reused (and adjusted) when total lines changed, but
                // visible lines unchanged
                expected_hovered_word = expected_hovered_word.with_line(-4);
                cx.assert_hovered_word(Some(&expected_hovered_word));
                None
            });
        }

        #[gpui::test]
        async fn test_ctrl_hover_with_changing_bounds(cx: &mut TestAppContext) {
            let (test_entities, mut expected_hovered_word, cx) =
                init_ctrl_hover_hyperlink_test_with_window(cx).await;
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.set_size_and_sync(TerminalBounds::new(
                    px(5.0),
                    px(5.0),
                    Bounds {
                        origin: GpuiPoint::default(),
                        size: Size {
                            width: px(161.8),
                            height: px(61.8),
                        },
                    },
                ));
                cx.assert_display_offset(0);
                cx.assert_visible_lines_match(vec![OUTPUT_ZED_DEV]);
                // Existing hovered word IS NOT reused when bounds change
                cx.assert_hovered_word(None);
                Some(Expected(Wakeups(1), Notifies(2)))
            });
            update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                cx.clear_window_secondary_key();
                // ...AND new hovered_word is set if secondary was held.
                expected_hovered_word = expected_hovered_word.with_id(expected_hovered_word.id + 1);
                cx.assert_hovered_word(Some(&expected_hovered_word));
                Some(Expected(Wakeups(0), Notifies(0)))
            });
        }

        #[gpui::test]
        async fn test_ctrl_hover_with_modifier_change_only(cx: &mut TestAppContext) {
            let (test_entities, mut expected_hovered_word, cx) =
                init_ctrl_hover_hyperlink_test_with_window(cx).await;
            for _ in 0..10 {
                update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                    cx.try_modifiers_change(default());
                    Some(Expected(Wakeups(0), Notifies(0)))
                });
                update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                    // Existing hovered_word cleared when secondary not held
                    cx.assert_hovered_word(None);

                    cx.try_modifiers_change(Modifiers::secondary_key());
                    Some(Expected(Wakeups(0), Notifies(2)))
                });
                update_test_entities(&test_entities, cx, |cx: &mut HyperlinkVisualTestContext| {
                    expected_hovered_word =
                        expected_hovered_word.with_id(expected_hovered_word.id + 1);
                    // hovered_word set when secondary is held
                    cx.assert_hovered_word(Some(&expected_hovered_word));
                    None
                });
            }
        }
    }

    /// Changes into a subfolder in a real shell, runs `command`, which has to print `main.rs` in
    /// the top left corner, and returns the folder in which a secondary click looks for the file.
    #[cfg(unix)]
    async fn directory_of_clicked_link_after(
        command: &str,
        cx: &mut TestAppContext,
    ) -> (Option<PathBuf>, PathBuf) {
        init_test(cx);
        cx.executor().allow_parking();

        let tree = TempTree::new(json!({ "nested": {} }));
        let root = tree.path().canonicalize().unwrap();
        let nested = root.join("nested");
        let builder = cx
            .update(|cx| {
                TerminalBuilder::new(
                    Some(root),
                    TerminalMode::interactive(),
                    Shell::Program("/bin/sh".to_string()),
                    HashMap::default(),
                    SettingsCursorShape::default(),
                    AlternateScroll::On,
                    None,
                    vec!["[^ ]+".to_string()],
                    Duration::from_secs(1),
                    false,
                    0,
                    cx,
                    vec![],
                    PathStyle::local(),
                )
            })
            .await
            .unwrap();
        let window = cx.add_empty_window();
        let terminal = window.new(|cx| builder.subscribe(cx));
        let opened = Arc::new(Mutex::new(None));
        window
            .update(|_, cx| {
                let opened = opened.clone();
                cx.subscribe(&terminal, move |_, event, _| {
                    if let Event::Open(MaybeNavigationTarget::PathLike(target)) = event {
                        *opened.lock() = Some(target.clone());
                    }
                })
            })
            .detach();
        let run = |command: &str, window: &mut VisualTestContext| {
            terminal.update(window, |terminal, _| {
                terminal.input(format!("{command}\r").into_bytes())
            });
        };
        let draw = |window: &mut VisualTestContext| {
            terminal.update_in(window, |terminal, window, cx| terminal.sync(window, cx));
        };

        terminal.update(window, |terminal, _| {
            terminal.set_size(TerminalBounds::new(
                px(20.),
                px(10.),
                bounds(point(px(0.), px(0.)), size(px(800.), px(480.))),
            ))
        });
        draw(window);
        run("seq 1 60", window);
        assert_content_eventually(&terminal, "59\n60", window).await;
        run("cd nested", window);
        run("echo moved", window);
        for _ in 0..500 {
            if terminal.read_with(window, |terminal, _| terminal.working_directory())
                == Some(nested.clone())
            {
                break;
            }
            window
                .background_executor
                .timer(Duration::from_millis(10))
                .await;
        }
        assert_eq!(
            terminal.read_with(window, |terminal, _| terminal.working_directory()),
            Some(nested.clone())
        );
        draw(window);

        run(command, window);
        for _ in 0..500 {
            if terminal
                .read_with(window, |terminal, _| terminal.get_content())
                .starts_with("main.rs")
            {
                break;
            }
            window
                .background_executor
                .timer(Duration::from_millis(10))
                .await;
        }
        draw(window);
        assert!(
            terminal
                .read_with(window, |terminal, _| terminal.get_content())
                .starts_with("main.rs")
        );

        let position = point(px(15.), px(10.));
        terminal.update(window, |terminal, cx| {
            terminal.mouse_down(
                &MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::secondary_key(),
                    click_count: 1,
                    first_mouse: false,
                },
                MouseInputMode::ReportToTerminal,
                cx,
            );
            terminal.mouse_up(
                &MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::secondary_key(),
                    click_count: 1,
                },
                cx,
            );
        });
        draw(window);
        window.run_until_parked();

        let target = opened.lock().clone().expect("the click opens the file");
        assert_eq!(target.maybe_path, "main.rs");
        (target.working_directory, nested)
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_link_in_a_full_screen_program_resolves_in_its_directory(cx: &mut TestAppContext) {
        let (directory, expected) =
            directory_of_clicked_link_after("printf '\\033[?1049h\\033[Hmain.rs'; sleep 30", cx)
                .await;
        assert_eq!(directory, Some(expected));
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn test_link_after_a_program_cleared_the_scrollback_resolves_in_the_current_directory(
        cx: &mut TestAppContext,
    ) {
        let (directory, expected) = directory_of_clicked_link_after(
            "printf '\\033[H\\033[2J\\033[3Jmain.rs'; sleep 30",
            cx,
        )
        .await;
        assert_eq!(directory, Some(expected));
    }

    #[gpui::test]
    async fn test_output_does_not_copy_the_selected_text_on_every_frame(cx: &mut TestAppContext) {
        let (terminal, window) = init_terminal_test_with_window(cx, b"");
        let lines = (0..2000).map(|line| format!("line {line}\n")).join("");
        terminal.update_in(window, |terminal, window, cx| {
            terminal.write_output(lines.as_bytes(), cx);
            terminal.select_all();
            terminal.sync(window, cx);
        });

        alacritty::SELECTION_COPIES.with(|copies| copies.set(0));
        for _ in 0..10 {
            terminal.update_in(window, |terminal, window, cx| {
                terminal.write_output(b"more\n", cx);
                terminal.sync(window, cx);
            });
        }
        assert!(terminal.read_with(window, |terminal, _| {
            terminal.last_content.selection.is_some()
        }));
        assert_eq!(alacritty::SELECTION_COPIES.with(|copies| copies.get()), 0);
    }

    /// Polls the terminal content until `expected` appears, or panics after ~1s.
    /// The PTY IO thread writes into the terminal grid independently of the
    /// GPUI executor, so we need a real-time polling loop to synchronize.
    async fn assert_content_eventually(
        terminal: &Entity<Terminal>,
        expected: &str,
        cx: &mut TestAppContext,
    ) {
        let mut content = String::new();
        for _ in 0..100 {
            content = terminal.update(cx, |term, _| term.get_content());
            if content.contains(expected) {
                return;
            }
            cx.background_executor
                .timer(Duration::from_millis(10))
                .await;
        }
        panic!("Expected terminal content to contain {expected:?}, got: {content}");
    }

    #[cfg(unix)]
    async fn assert_foreground_process_command_eventually(
        terminal: &Entity<Terminal>,
        expected: &str,
        cx: &mut TestAppContext,
    ) {
        let mut command_name = None;
        for _ in 0..100 {
            terminal.update(cx, |terminal, _| {
                if let TerminalType::Pty { info, .. } = &terminal.terminal_type {
                    info.load_for_test();
                }
            });
            command_name =
                terminal.update(cx, |terminal, _| terminal.foreground_process_command_name());
            if command_name.as_deref() == Some(expected) {
                return;
            }
            cx.background_executor
                .timer(Duration::from_millis(10))
                .await;
        }
        let process_info = terminal.update(cx, |terminal, _| match &terminal.terminal_type {
            TerminalType::Pty { info, .. } => format!(
                "pid={:?}, fallback_pid={:?}, has_current_info={}",
                info.pid(),
                info.pid_getter().fallback_pid(),
                info.current.read().is_some()
            ),
            TerminalType::DisplayOnly => "display-only".to_string(),
        });
        panic!(
            "Expected foreground process command name to be {expected:?}, got {command_name:?}; process info: {process_info:?}"
        );
    }

    /// The parse buffer `write_output` needs is only built for injected bytes and
    /// must not outlive the command, even though the terminal does.
    #[gpui::test]
    async fn test_release_pty_resources_drops_an_allocated_parse_buffer(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (terminal, completion_rx) = build_test_terminal(cx, "echo", &["captured_output"]).await;

        assert!(
            terminal.read_with(cx, |terminal, _| terminal.output_processor.is_none()),
            "a terminal that received no injected output should not hold a parse buffer"
        );

        assert_eq!(
            completion_rx.recv().await.ok().flatten(),
            Some(ExitStatus::default())
        );
        assert_content_eventually(&terminal, "captured_output", cx).await;

        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"injected_before_release\n", cx);
            terminal.write_raw_output(b"\x1b[", cx);
        });
        assert!(
            terminal.read_with(cx, |terminal, _| terminal.output_processor.is_some()),
            "injecting output should build the parse buffer"
        );

        terminal.update(cx, |terminal, _| terminal.release_pty_resources());
        assert!(
            terminal.read_with(cx, |terminal, _| terminal.output_processor.is_none()),
            "releasing the PTY should drop the parse buffer"
        );

        assert_content_eventually(&terminal, "captured_output", cx).await;
        terminal.update(cx, |terminal, cx| {
            terminal.write_output(b"injected_after_release\n", cx);
        });
        assert!(
            terminal.read_with(cx, |terminal, _| terminal.output_processor.is_some()),
            "injecting output after a release should build a new parse buffer"
        );
        assert_content_eventually(&terminal, "injected_after_release", cx).await;
    }

    mod perf {
        use super::{super::*, init_terminal_test_with_window};
        use gpui::{ScrollDelta, ScrollWheelEvent, TestAppContext, VisualContext, point};
        use util::default;
        use util_macros::perf;

        #[perf]
        #[gpui::test]
        async fn scroll_long_line_benchmark(cx: &mut TestAppContext) {
            let (terminal, cx) =
                init_terminal_test_with_window(cx, "long line ".repeat(1000).as_bytes());
            let wobble = point(FIND_HYPERLINK_THROTTLE_PX, px(0.0));
            let mut scroll_by = |lines: i32| {
                cx.update_window_entity(&terminal, |terminal, window, cx| {
                    let bounds = terminal.last_content.terminal_bounds.bounds;
                    let center = bounds.origin + bounds.center();
                    let position = center + wobble * lines as f32;

                    terminal.mouse_move(
                        &MouseMoveEvent {
                            position,
                            ..default()
                        },
                        MouseInputMode::ReportToTerminal,
                        cx,
                    );

                    terminal.scroll_wheel(
                        &ScrollWheelEvent {
                            position,
                            delta: ScrollDelta::Lines(GpuiPoint::new(0.0, lines as f32)),
                            ..default()
                        },
                        1.0,
                        MouseInputMode::ReportToTerminal,
                    );

                    assert!(
                        terminal
                            .events
                            .iter()
                            .any(|event| matches!(event, InternalEvent::Scroll(_))),
                        "Should have Scroll event when scrolling within terminal bounds"
                    );
                    terminal.sync(window, cx);
                });
            };

            for _ in 0..20000 {
                scroll_by(1);
                scroll_by(-1);
            }
        }

        #[test]
        fn test_num_lines_float_precision() {
            let line_heights = [
                20.1f32, 16.7, 18.3, 22.9, 14.1, 15.6, 17.8, 19.4, 21.3, 23.7,
            ];
            for &line_height in &line_heights {
                for n in 1..=100 {
                    let height = n as f32 * line_height;
                    let bounds = TerminalBounds::new(
                        px(line_height),
                        px(8.0),
                        Bounds {
                            origin: GpuiPoint::default(),
                            size: Size {
                                width: px(800.0),
                                height: px(height),
                            },
                        },
                    );
                    assert_eq!(
                        bounds.num_lines(),
                        n,
                        "num_lines() should be {n} for height={height}, line_height={line_height}"
                    );
                }
            }
        }

        #[test]
        fn test_num_columns_float_precision() {
            let cell_widths = [8.1f32, 7.3, 9.7, 6.9, 10.1];
            for &cell_width in &cell_widths {
                for n in 1..=200 {
                    let width = n as f32 * cell_width;
                    let bounds = TerminalBounds::new(
                        px(20.0),
                        px(cell_width),
                        Bounds {
                            origin: GpuiPoint::default(),
                            size: Size {
                                width: px(width),
                                height: px(400.0),
                            },
                        },
                    );
                    assert_eq!(
                        bounds.num_columns(),
                        n,
                        "num_columns() should be {n} for width={width}, cell_width={cell_width}"
                    );
                }
            }
        }
    }

    fn make_display_only_terminal() -> Terminal {
        let dispatcher = gpui::TestDispatcher::new(rand::random());
        let executor = gpui::BackgroundExecutor::new(std::sync::Arc::new(dispatcher));
        TerminalBuilder::new_display_only(
            SettingsCursorShape::default(),
            AlternateScroll::On,
            None,
            0,
            &executor,
            PathStyle::local(),
        )
        .terminal
    }

    #[test]
    fn test_cwd_at_line_empty_history_returns_none() {
        let terminal = make_display_only_terminal();
        assert_eq!(terminal.cwd_at_line(0, 0), None);
    }

    #[test]
    fn test_cwd_at_line_returns_cwd_for_line_at_or_after_recorded_position() {
        let mut terminal = make_display_only_terminal();
        let working_directory_a = PathBuf::from("/home/user/project_a");
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 5,
            working_directory: working_directory_a.clone(),
        });

        // click_pos = history_size(5) + line(3) = 8 >= 5
        assert_eq!(
            terminal.cwd_at_line(3, 5),
            Some(working_directory_a.clone())
        );
        // click_pos = history_size(5) + line(0) = 5 == 5 (exact match)
        assert_eq!(terminal.cwd_at_line(0, 5), Some(working_directory_a));
    }

    #[test]
    fn test_cwd_at_line_ignores_history_at_scrollback_cap() {
        let mut terminal = make_display_only_terminal();
        terminal.term_config.scrolling_history = 10;
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 0,
            working_directory: PathBuf::from("/stale/cwd"),
        });

        assert_eq!(terminal.cwd_at_line(-5, 10), None);
    }

    #[test]
    fn test_cwd_at_line_returns_none_when_line_is_before_any_recorded_cwd() {
        let mut terminal = make_display_only_terminal();
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 10,
            working_directory: PathBuf::from("/home/user/project_a"),
        });

        // click_pos = 0 + 3 = 3 < 10, no match, falls back to working_directory (None)
        assert_eq!(terminal.cwd_at_line(3, 0), None);
    }

    #[test]
    fn test_cwd_at_line_selects_most_recent_cwd_before_click() {
        let mut terminal = make_display_only_terminal();
        let working_directory_a = PathBuf::from("/home/user/project_a");
        let working_directory_b = PathBuf::from("/home/user/project_b");
        let working_directory_c = PathBuf::from("/home/user/project_c");
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 0,
            working_directory: working_directory_a.clone(),
        });
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 10,
            working_directory: working_directory_b.clone(),
        });
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 20,
            working_directory: working_directory_c.clone(),
        });

        // click_pos=5: between 0 and 10, working_directory_a
        assert_eq!(terminal.cwd_at_line(5, 0), Some(working_directory_a));
        // click_pos=15: between 10 and 20, working_directory_b
        assert_eq!(terminal.cwd_at_line(15, 0), Some(working_directory_b));
        // click_pos=25: after 20, working_directory_c
        assert_eq!(terminal.cwd_at_line(25, 0), Some(working_directory_c));
    }

    #[test]
    fn test_record_cwd_change_stores_entry_at_current_cursor_position() {
        let mut terminal = make_display_only_terminal();
        let working_directory = PathBuf::from("/tmp/test");
        terminal.record_cwd_change(working_directory.clone());

        assert_eq!(terminal.cwd_history.len(), 1);
        let entry = &terminal.cwd_history[0];
        assert_eq!(entry.scrollback_position, 0);
        assert_eq!(entry.working_directory, working_directory);
    }

    #[test]
    fn test_record_cwd_change_uses_command_boundary() {
        let mut terminal = make_display_only_terminal();
        terminal.write_input(b"\r".to_vec());
        assert_eq!(terminal.pending_cwd_boundary, Some(0));

        let working_directory = PathBuf::from("/tmp/test");
        terminal.record_cwd_change(working_directory.clone());

        assert_eq!(terminal.pending_cwd_boundary, None);
        assert_eq!(
            terminal.cwd_history,
            vec![CwdHistoryEntry {
                scrollback_position: 0,
                working_directory,
            }]
        );
    }

    #[test]
    fn test_remote_terminal_does_not_record_local_cwd() {
        let mut terminal = make_display_only_terminal();
        terminal.is_remote_terminal = true;
        terminal.write_input(b"\r".to_vec());
        terminal.record_cwd_change(PathBuf::from("/local/ssh/cwd"));

        assert_eq!(terminal.pending_cwd_boundary, None);
        assert!(terminal.cwd_history.is_empty());
        assert_eq!(terminal.cwd_at_line(0, 0), None);
    }

    #[test]
    fn test_reset_cwd_history_discards_stale_coordinates() {
        let mut terminal = make_display_only_terminal();
        terminal.cwd_history.push(CwdHistoryEntry {
            scrollback_position: 42,
            working_directory: PathBuf::from("/tmp/test"),
        });
        terminal.pending_cwd_boundary = Some(43);

        terminal.reset_cwd_history();

        assert!(terminal.cwd_history.is_empty());
        assert_eq!(terminal.pending_cwd_boundary, None);
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use gpui::{Bounds, Hsla, Point as GpuiPoint, px, size};
    use std::io;

    macro_rules! normalize_command_cases {
        ($($name:ident: $input:expr => $expected:expr;)*) => {
            $(
                #[test]
                fn $name() {
                    assert_eq!(
                        normalize_path_command_name($input).as_deref(),
                        $expected
                    );
                }
            )*
        };
    }

    normalize_command_cases! {
        normalize_lowercases_simple_command: "claude" => Some("claude");
        normalize_lowercases_mixed_case: "Cargo" => Some("cargo");
        normalize_strips_exe_suffix: "node.exe" => Some("node");
        normalize_strips_cmd_suffix_case_insensitively: "PYTHON.CMD" => Some("python");
        normalize_strips_bat_suffix: "script.bat" => Some("script");
        normalize_strips_ps1_suffix: "tool.ps1" => Some("tool");
        normalize_strips_only_last_suffix: "tool.exe.exe" => Some("tool.exe");
        normalize_keeps_non_executable_dot_suffix: "tool.exe.bak" => Some("tool.exe.bak");
        normalize_trims_surrounding_whitespace: "  claude  " => Some("claude");
        normalize_rejects_empty: "" => None;
        normalize_rejects_whitespace_only: "   " => None;
        normalize_rejects_leading_dot: ".hidden-agent" => None;
        normalize_rejects_leading_dash: "-flag" => None;
        normalize_rejects_slash_path: "/usr/local/bin/cargo" => None;
        normalize_rejects_relative_slash_path: "./local-agent" => None;
        normalize_rejects_parent_slash_path: "../local-agent" => None;
        normalize_rejects_backslash_path: "dir\\agent.exe" => None;
        normalize_rejects_spaces: "agent with spaces" => None;
        normalize_rejects_non_ascii: "agent-é" => None;
        normalize_accepts_digits: "123" => Some("123");
        normalize_accepts_underscore_and_dash_and_dot: "my-agent_cli.1" => Some("my-agent_cli.1");
        normalize_accepts_name_named_exe: "exe" => Some("exe");
    }

    #[test]
    fn normalize_rejects_command_longer_than_limit() {
        let max = "a".repeat(64);
        assert_eq!(
            normalize_path_command_name(&max).as_deref(),
            Some(max.as_str())
        );
        let too_long = "a".repeat(65);
        assert_eq!(normalize_path_command_name(&too_long), None);
    }

    #[test]
    fn normalize_truncation_can_leave_empty_command_after_suffix_strip() {
        assert_eq!(normalize_path_command_name(".exe"), None);
        assert_eq!(normalize_path_command_name("x.EXE"), Some("x".to_string()));
    }

    macro_rules! foreground_command_cases {
        ($($name:ident: [$($arg:expr),*] => $expected:expr;)*) => {
            $(
                #[test]
                fn $name() {
                    let argv: Vec<String> = vec![$($arg.to_string()),*];
                    assert_eq!(
                        foreground_process_command_from_argv(&argv).as_deref(),
                        $expected
                    );
                }
            )*
        };
    }

    foreground_command_cases! {
        foreground_empty_argv_is_none: [] => None;
        foreground_simple_command: ["claude", "--continue"] => Some("claude");
        foreground_normalizes_command_case: ["Claude"] => Some("claude");
        foreground_node_uses_script_stem: ["node", "/opt/bin/claude"] => Some("claude");
        foreground_node_uses_package_name_from_index: ["node", "/opt/@google/gemini-cli/dist/index.js"] => Some("gemini");
        foreground_node_strips_cli_suffix_from_package: ["node", "/opt/my-cli/dist/index.js"] => Some("my");
        foreground_node_keeps_package_name_without_suffix: ["node", "/opt/myagent/dist/index.js"] => Some("myagent");
        foreground_node_index_without_package_keeps_node: ["node", "/index.js"] => Some("node");
        foreground_node_skips_flag_arguments: ["node", "--experimental-vm-modules", "app.js"] => Some("app");
        foreground_node_without_script_keeps_node: ["node", "--inspect"] => Some("node");
        foreground_node_without_args_keeps_node: ["node"] => Some("node");
        foreground_python_uses_script_stem: ["python3", "/home/me/codex.py"] => Some("codex");
        foreground_python_long_form_uses_script_stem: ["python", "/scripts/tool"] => Some("tool");
        foreground_python_uses_first_non_flag_script_argument: ["python", "-m", "module"] => Some("module");
        foreground_bun_uses_script_stem: ["bun", "/project/server.tsx"] => Some("server");
        foreground_deno_uses_first_normalizable_argument: ["deno", "run", "main.ts"] => Some("run");
        foreground_normalizes_interpreter_case: ["NODE", "app.js"] => Some("app");
        foreground_normalizes_interpreter_exe: ["node.exe", "app.js"] => Some("app");
        foreground_non_interpreter_ignores_script: ["bash", "script.sh"] => Some("bash");
        foreground_path_first_argument_is_rejected: ["/usr/bin/node", "/app.js"] => None;
    }

    #[test]
    fn foreground_interpreter_script_flag_is_skipped() {
        let argv = vec![
            "node".to_string(),
            "---flag".to_string(),
            "app.mjs".to_string(),
        ];
        assert_eq!(
            foreground_process_command_from_argv(&argv).as_deref(),
            Some("app")
        );
    }

    macro_rules! harness_cases {
        ($($name:ident: $command:expr => $expected:expr;)*) => {
            $(
                #[test]
                fn $name() {
                    assert_eq!(
                        ai_harness_for_command($command).map(|harness| harness.name),
                        $expected
                    );
                }
            )*
        };
    }

    harness_cases! {
        harness_claude_is_named_claude_code: "claude" => Some("Claude Code");
        harness_codex_is_named_codex: "codex" => Some("Codex");
        harness_gemini_is_named_gemini_cli: "gemini" => Some("Gemini CLI");
        harness_opencode_is_named_opencode: "opencode" => Some("OpenCode");
        harness_copilot_is_named_copilot_cli: "copilot" => Some("Copilot CLI");
        harness_cursor_agent_is_named_cursor_agent: "cursor-agent" => Some("Cursor Agent");
        harness_amp_is_named_amp: "amp" => Some("Amp");
        harness_aider_is_named_aider: "aider" => Some("Aider");
        harness_qwen_is_named_qwen_code: "qwen" => Some("Qwen Code");
        harness_crush_is_named_crush: "crush" => Some("Crush");
        harness_goose_is_named_goose: "goose" => Some("Goose");
        harness_droid_is_named_droid: "droid" => Some("Droid");
        harness_kiro_cli_is_named_kiro_cli: "kiro-cli" => Some("Kiro CLI");
        harness_kiro_cli_chat_is_named_kiro_cli: "kiro-cli-chat" => Some("Kiro CLI");
        harness_omp_is_named_omp: "omp" => Some("omp");
        harness_unknown_command_is_none: "zsh" => None;
        harness_uppercase_command_is_not_matched: "Claude" => None;
        harness_empty_command_is_none: "" => None;
    }

    #[test]
    fn ai_harness_commands_are_unique() {
        let mut commands: Vec<&str> = AI_HARNESSES.iter().map(|harness| harness.command).collect();
        let count = commands.len();
        commands.sort_unstable();
        commands.dedup();
        assert_eq!(commands.len(), count);
        assert_eq!(count, 15);
    }

    macro_rules! session_title_cases {
        ($($name:ident: $title:expr => $expected:expr;)*) => {
            $(
                #[test]
                fn $name() {
                    assert_eq!(
                        agent_session_title($title).as_deref(),
                        $expected
                    );
                }
            )*
        };
    }

    session_title_cases! {
        session_title_strips_pi_and_arrow: "π > Explore" => Some("Explore");
        session_title_strips_pi_and_bang: "π ! Explore" => Some("Explore");
        session_title_strips_pi_and_spinner: "π ⠋ Fix login" => Some("Fix login");
        session_title_strips_star_glyph: "✳ Review the diff" => Some("Review the diff");
        session_title_strips_plain_glyph: "- leading glyph" => Some("leading glyph");
        session_title_accepts_plain_title: "plain title" => Some("plain title");
        session_title_trims_wrapping_whitespace: "  π > trim  " => Some("trim");
        session_title_rejects_empty_string: "" => None;
        session_title_rejects_whitespace_only: "   " => None;
        session_title_rejects_pi_only: "π" => None;
        session_title_rejects_isolated_glyph: "✳" => None;
        session_title_strips_pi_spinner_before_ascii_name: "π ⠋ Fix" => Some("Fix");
        session_title_rejects_non_ascii_name: "π Fix Проверить" => None;
        session_title_rejects_non_ascii_plain: "日本語" => None;
        session_title_keeps_numbers: "3 tests failing" => Some("3 tests failing");
        session_title_keeps_single_letter: "a" => Some("a");
    }

    #[test]
    fn session_title_requires_whitespace_after_glyph() {
        assert_eq!(agent_session_title("✳Review"), None);
    }

    #[test]
    fn session_title_rejects_unicode_title() {
        assert_eq!(agent_session_title("π > Проверить tsconfig"), None);
    }

    #[test]
    fn strip_ansi_text_handles_plain_text() {
        assert_eq!(strip_ansi_text(b"plain text"), "plain text");
        assert_eq!(strip_ansi_text(b""), "");
    }

    #[test]
    fn strip_ansi_text_removes_multiple_sgr_codes() {
        assert_eq!(
            strip_ansi_text(b"\x1b[1;31mbold red\x1b[0m normal"),
            "bold red normal"
        );
    }

    #[test]
    fn strip_ansi_text_truncates_on_carriage_return() {
        assert_eq!(strip_ansi_text(b"abc\rdef"), "def");
        assert_eq!(strip_ansi_text(b"abc\rde\rf"), "f");
        assert_eq!(strip_ansi_text(b"done\r\nnext"), "\nnext");
    }

    #[test]
    fn strip_ansi_text_handles_newlines_and_tabs() {
        assert_eq!(strip_ansi_text(b"a\nb\tc"), "a\nb\tc");
    }

    #[test]
    fn strip_ansi_text_ignores_escape_sequences_before_plain_characters() {
        assert_eq!(
            strip_ansi_text(b"\x1b[38;5;196mred\x1b[39m after"),
            "red after"
        );
    }

    #[test]
    fn parse_ansi_empty_input_has_no_spans() {
        let parsed = parse_ansi_text(b"");
        assert_eq!(parsed.text, "");
        assert!(parsed.foreground_spans.is_empty());
        assert!(parsed.background_spans.is_empty());
    }

    #[test]
    fn parse_ansi_plain_text_has_uncolored_spans() {
        let parsed = parse_ansi_text(b"plain");
        assert_eq!(parsed.text, "plain");
        assert_eq!(parsed.foreground_spans, vec![(0..5, None)]);
        assert_eq!(parsed.background_spans, vec![(0..5, None)]);
    }

    #[test]
    fn parse_ansi_reset_closes_red_span_without_trailing_empty_span() {
        let parsed = parse_ansi_text(b"\x1b[31mred\x1b[0m");
        assert_eq!(parsed.text, "red");
        assert_eq!(
            parsed.foreground_spans,
            vec![(0..0, None), (0..3, Some(Color::Named(NamedColor::Red))),]
        );
        assert_eq!(parsed.background_spans, vec![(0..3, None)]);
    }

    #[test]
    fn parse_ansi_records_multiple_color_changes() {
        let parsed = parse_ansi_text(b"\x1b[31ma\x1b[32mb\x1b[0mc");
        assert_eq!(parsed.text, "abc");
        assert_eq!(
            parsed.foreground_spans,
            vec![
                (0..0, None),
                (0..1, Some(Color::Named(NamedColor::Red))),
                (1..2, Some(Color::Named(NamedColor::Green))),
                (2..3, None),
            ]
        );
    }

    #[test]
    fn parse_ansi_supports_indexed_colors() {
        let parsed = parse_ansi_text(b"\x1b[38;5;196mX\x1b[48;5;21mY\x1b[0m");
        assert_eq!(parsed.text, "XY");
        assert_eq!(
            parsed.foreground_spans,
            vec![(0..0, None), (0..2, Some(Color::Indexed(196))),]
        );
        assert_eq!(
            parsed.background_spans,
            vec![(0..1, None), (1..2, Some(Color::Indexed(21))),]
        );
    }

    #[test]
    fn parse_ansi_supports_truecolor() {
        let parsed = parse_ansi_text(b"\x1b[38;2;1;2;3mX\x1b[48;2;4;5;6mY\x1b[0m");
        assert_eq!(parsed.text, "XY");
        assert_eq!(
            parsed.foreground_spans,
            vec![
                (0..0, None),
                (0..2, Some(Color::Spec(Rgb { r: 1, g: 2, b: 3 }))),
            ]
        );
        assert_eq!(
            parsed.background_spans,
            vec![
                (0..1, None),
                (1..2, Some(Color::Spec(Rgb { r: 4, g: 5, b: 6 }))),
            ]
        );
    }

    #[test]
    fn parse_ansi_ignores_non_color_attributes() {
        let parsed = parse_ansi_text(b"\x1b[1mbold\x1b[0m");
        assert_eq!(parsed.text, "bold");
        assert_eq!(parsed.foreground_spans, vec![(0..4, None)]);
        assert_eq!(parsed.background_spans, vec![(0..4, None)]);
    }

    #[test]
    fn modes_contains_and_intersects_work_for_flags() {
        let modes = Modes::APP_CURSOR | Modes::BRACKETED_PASTE;
        assert!(modes.contains(Modes::APP_CURSOR));
        assert!(modes.contains(Modes::BRACKETED_PASTE));
        assert!(!modes.contains(Modes::ALT_SCREEN));
        assert!(modes.intersects(Modes::APP_CURSOR | Modes::ALT_SCREEN));
        assert!(!modes.intersects(Modes::ALT_SCREEN | Modes::MOUSE_DRAG));
    }

    #[test]
    fn modes_insert_and_remove_toggle_flags() {
        let mut modes = Modes::empty();
        modes.insert(Modes::APP_KEYPAD);
        assert!(modes.contains(Modes::APP_KEYPAD));
        modes.insert(Modes::LINE_WRAP);
        assert!(modes.contains(Modes::LINE_WRAP));
        modes.remove(Modes::APP_KEYPAD);
        assert!(!modes.contains(Modes::APP_KEYPAD));
        assert!(modes.contains(Modes::LINE_WRAP));
    }

    #[test]
    fn modes_mouse_mode_is_union_of_mouse_flags() {
        assert!(Modes::MOUSE_MODE.contains(Modes::MOUSE_REPORT_CLICK));
        assert!(Modes::MOUSE_MODE.contains(Modes::MOUSE_DRAG));
        assert!(Modes::MOUSE_MODE.contains(Modes::MOUSE_MOTION));
        assert!(!Modes::MOUSE_MODE.contains(Modes::ALT_SCREEN));
    }

    #[test]
    fn modes_bitor_assign_combines_flags() {
        let mut modes = Modes::NONE;
        modes |= Modes::SGR_MOUSE;
        modes |= Modes::UTF8_MOUSE;
        assert!(modes.intersects(Modes::SGR_MOUSE));
        assert!(modes.intersects(Modes::UTF8_MOUSE));
        assert_eq!(modes.contains(Modes::MOUSE_DRAG), false);
    }

    #[test]
    fn range_reports_start_end_and_contains() {
        let range = Range::new(Point::new(1, 2), Point::new(3, 4));
        assert_eq!(range.start(), Point::new(1, 2));
        assert_eq!(range.end(), Point::new(3, 4));
        assert!(range.contains(Point::new(1, 2)));
        assert!(range.contains(Point::new(2, 0)));
        assert!(range.contains(Point::new(3, 4)));
        assert!(!range.contains(Point::new(1, 1)));
        assert!(!range.contains(Point::new(3, 5)));
    }

    #[test]
    fn range_ordering_compares_points() {
        assert!(Point::new(0, 0) < Point::new(0, 1));
        assert!(Point::new(0, 9) < Point::new(1, 0));
        assert_eq!(
            Range::new(Point::new(0, 0), Point::new(1, 0)),
            Range::new(Point::new(0, 0), Point::new(1, 0))
        );
    }

    #[test]
    fn selection_range_point_range_matches_endpoints() {
        let selection = SelectionRange {
            start: Point::new(0, 2),
            end: Point::new(1, 3),
            is_block: true,
        };
        let range = selection.point_range();
        assert_eq!(range.start(), selection.start);
        assert_eq!(range.end(), selection.end);
    }

    #[test]
    fn cell_test_helpers_update_character_and_zerowidth() {
        let mut cell = Cell::default();
        cell.set_character('x');
        assert_eq!(cell.character(), 'x');
        assert_eq!(cell.zerowidth(), None);
        cell.push_zerowidth('a');
        cell.push_zerowidth('b');
        assert_eq!(cell.zerowidth(), Some(&['a', 'b'][..]));
    }

    #[test]
    fn cell_default_has_no_style_modifiers() {
        let cell = Cell::default();
        assert!(!cell.is_inverse());
        assert!(!cell.is_wide_char_spacer());
        assert!(!cell.is_dim());
        assert!(!cell.has_underline());
        assert!(!cell.has_undercurl());
        assert!(!cell.has_strikeout());
        assert!(!cell.is_bold());
        assert!(!cell.is_italic());
        assert!(!cell.has_visible_style_modifier());
    }

    #[test]
    fn cursor_shape_conversions_cover_all_settings_values() {
        assert_eq!(
            CursorShape::from(SettingsCursorShape::Block),
            CursorShape::Block
        );
        assert_eq!(
            CursorShape::from(SettingsCursorShape::Underline),
            CursorShape::Underline
        );
        assert_eq!(
            CursorShape::from(SettingsCursorShape::Bar),
            CursorShape::Bar
        );
        assert_eq!(
            CursorShape::from(SettingsCursorShape::Hollow),
            CursorShape::HollowBlock
        );
    }

    #[test]
    fn terminal_bounds_getters_return_constructed_values() {
        let bounds = TerminalBounds::new(
            px(12.),
            px(8.),
            Bounds {
                origin: GpuiPoint::default(),
                size: size(px(80.), px(120.)),
            },
        );
        assert_eq!(bounds.line_height(), px(12.));
        assert_eq!(bounds.cell_width(), px(8.));
        assert_eq!(bounds.height(), px(120.));
        assert_eq!(bounds.width(), px(80.));
        assert_eq!(bounds.num_lines(), 10);
        assert_eq!(bounds.num_columns(), 10);
    }

    #[test]
    fn terminal_bounds_default_matches_debug_constants() {
        let bounds = TerminalBounds::default();
        assert_eq!(bounds.line_height(), DEBUG_LINE_HEIGHT);
        assert_eq!(bounds.cell_width(), DEBUG_CELL_WIDTH);
        assert_eq!(bounds.width(), DEBUG_TERMINAL_WIDTH);
        assert_eq!(bounds.height(), DEBUG_TERMINAL_HEIGHT);
    }

    #[test]
    fn terminal_bounds_round_dimensions_with_float_tolerance() {
        let bounds = TerminalBounds::new(
            px(20.1),
            px(8.1),
            Bounds {
                origin: GpuiPoint::default(),
                size: size(px(81.), px(201.)),
            },
        );
        assert_eq!(bounds.num_lines(), 10);
        assert_eq!(bounds.num_columns(), 10);
    }

    #[test]
    fn normalize_terminal_bounds_enforces_minimum_cell_size() {
        let tiny = TerminalBounds::new(
            px(10.),
            px(8.),
            Bounds {
                origin: GpuiPoint::default(),
                size: size(px(2.), px(3.)),
            },
        );
        let normalized = normalize_terminal_bounds(tiny);
        assert_eq!(normalized.width(), px(8.));
        assert_eq!(normalized.height(), px(10.));
        assert_eq!(normalized.num_columns(), 1);
        assert_eq!(normalized.num_lines(), 1);
    }

    #[test]
    fn normalize_terminal_bounds_keeps_larger_size() {
        let bounds = TerminalBounds::new(
            px(10.),
            px(8.),
            Bounds {
                origin: GpuiPoint::default(),
                size: size(px(80.), px(50.)),
            },
        );
        assert_eq!(normalize_terminal_bounds(bounds), bounds);
    }

    #[test]
    fn insert_zed_terminal_env_sets_expected_variables() {
        let mut env = HashMap::default();
        insert_zed_terminal_env(&mut env, &"1.2.3");
        assert_eq!(env.get("ZED_TERM").map(String::as_str), Some("true"));
        assert_eq!(env.get("TERM_PROGRAM").map(String::as_str), Some("zed"));
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert_eq!(env.get("COLORTERM").map(String::as_str), Some("truecolor"));
        assert_eq!(
            env.get("TERM_PROGRAM_VERSION").map(String::as_str),
            Some("1.2.3")
        );
    }

    #[test]
    fn insert_zed_terminal_env_overwrites_existing_values() {
        let mut env = HashMap::default();
        env.insert("TERM".to_string(), "dumb".to_string());
        env.insert("TERM_PROGRAM_VERSION".to_string(), "old".to_string());
        insert_zed_terminal_env(&mut env, &9);
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert_eq!(
            env.get("TERM_PROGRAM_VERSION").map(String::as_str),
            Some("9")
        );
    }

    #[test]
    fn insert_zed_terminal_env_preserves_unrelated_variables() {
        let mut env = HashMap::default();
        env.insert("USER".to_string(), "me".to_string());
        insert_zed_terminal_env(&mut env, &"v");
        assert_eq!(env.get("USER").map(String::as_str), Some("me"));
        assert_eq!(env.len(), 6);
    }

    fn io_error() -> io::Error {
        io::Error::new(io::ErrorKind::Other, "boom")
    }

    #[test]
    fn terminal_error_display_includes_directory_shell_and_io_error() {
        let error = TerminalError {
            directory: Some(PathBuf::from("/tmp")),
            program: Some("bash".to_string()),
            args: Some(vec!["-l".to_string()]),
            title_override: Some("Zed".to_string()),
            source: io_error(),
        };
        assert_eq!(
            error.to_string(),
            "Working directory: /tmp Shell command: `bash -l (Zed)`, IOError: boom"
        );
    }

    #[test]
    fn terminal_error_display_without_directory_or_program_uses_placeholders() {
        let error = TerminalError {
            directory: None,
            program: None,
            args: None,
            title_override: None,
            source: io_error(),
        };
        let text = error.to_string();
        assert!(text.contains("<none specified>"));
        assert!(text.contains("<system defined shell>"));
        assert!(text.contains("IOError: boom"));
    }

    #[test]
    fn terminal_error_display_with_args_but_no_title_omits_parentheses() {
        let error = TerminalError {
            directory: Some(PathBuf::from("/work")),
            program: Some("sh".to_string()),
            args: Some(vec!["-c".to_string(), "true".to_string()]),
            title_override: None,
            source: io_error(),
        };
        assert!(error.to_string().contains("`sh -c true`"));
    }

    #[test]
    fn rgba_color_converts_primary_colors_to_hsla() {
        let red = rgba_color(255, 0, 0);
        assert_eq!(red.h, 0.0);
        assert_eq!(red.s, 1.0);
        assert_eq!(red.l, 0.5);
        assert_eq!(red.a, 1.0);

        let white = rgba_color(255, 255, 255);
        assert_eq!(white.s, 0.0);
        assert_eq!(white.l, 1.0);
        assert_eq!(white.a, 1.0);

        let black = rgba_color(0, 0, 0);
        assert_eq!(black.s, 0.0);
        assert_eq!(black.l, 0.0);
        assert_eq!(black.a, 1.0);
    }

    #[test]
    fn rgba_color_always_has_opaque_alpha() {
        for (r, g, b) in [(0, 0, 0), (1, 2, 3), (128, 128, 128), (255, 255, 255)] {
            let color: Hsla = rgba_color(r, g, b);
            assert_eq!(color.a, 1.0);
            assert!((0.0..=1.0).contains(&color.h));
            assert!((0.0..=1.0).contains(&color.s));
            assert!((0.0..=1.0).contains(&color.l));
        }
    }

    #[test]
    fn rgb_for_index_lower_bound_cube_entry() {
        assert_eq!(rgb_for_index(16), (0, 0, 0));
    }

    #[test]
    fn rgb_for_index_upper_bound_cube_entry() {
        assert_eq!(rgb_for_index(231), (5, 5, 5));
    }

    #[test]
    fn rgb_for_index_maps_known_midpoints() {
        assert_eq!(rgb_for_index(52), (1, 0, 0));
        assert_eq!(rgb_for_index(16 + 6), (0, 1, 0));
        assert_eq!(rgb_for_index(16 + 1), (0, 0, 1));
        assert_eq!(rgb_for_index(16 + 36 + 6 + 1), (1, 1, 1));
    }

    #[test]
    fn marker_and_command_reference_the_marker_id() {
        let marker = init_command_startup_marker(77);
        assert_eq!(marker, "__zed_init_command_ready_77__");
        assert!(init_command_startup_marker_command(ShellKind::Posix, 77).contains("77"));
    }

    #[test]
    fn distinct_marker_ids_produce_distinct_markers() {
        assert_ne!(
            init_command_startup_marker(1),
            init_command_startup_marker(2)
        );
    }

    #[test]
    fn posix_startup_marker_command_prints_split_marker() {
        let command = init_command_startup_marker_command(ShellKind::Posix, 5);
        assert!(command.starts_with("printf "));
        assert!(command.contains("__zed_init_command_ready_"));
        assert!(command.contains("__"));
        assert!(!command.contains("__zed_init_command_ready_5__"));
    }

    #[test]
    fn powershell_startup_marker_command_uses_write_output() {
        let command = init_command_startup_marker_command(ShellKind::PowerShell, 5);
        assert!(command.starts_with("Write-Output"));
        assert!(!command.contains("__zed_init_command_ready_5__"));
    }

    #[test]
    fn cmd_startup_marker_command_uses_nul_set() {
        let command = init_command_startup_marker_command(ShellKind::Cmd, 5);
        assert!(command.contains("<nul set /p"));
        assert!(!command.contains("__zed_init_command_ready_5__"));
    }

    #[test]
    fn nushell_startup_marker_command_uses_print() {
        let command = init_command_startup_marker_command(ShellKind::Nushell, 5);
        assert!(command.starts_with("print "));
        assert!(!command.contains("__zed_init_command_ready_5__"));
    }

    #[test]
    fn convert_lf_to_crlf_handles_empty_chunk_without_touching_state() {
        let mut previous_cr = true;
        assert!(convert_lf_to_crlf(b"", &mut previous_cr).is_empty());
        assert!(previous_cr);
    }

    #[test]
    fn convert_lf_to_crlf_converts_each_bare_lf() {
        let mut previous_cr = false;
        assert_eq!(
            convert_lf_to_crlf(b"a\nb\n", &mut previous_cr),
            b"a\r\nb\r\n"
        );
        assert!(!previous_cr);
    }

    #[test]
    fn convert_lf_to_crlf_does_not_double_crlf() {
        let mut previous_cr = false;
        assert_eq!(
            convert_lf_to_crlf(b"a\r\nb\r\n", &mut previous_cr),
            b"a\r\nb\r\n"
        );
    }

    #[test]
    fn convert_lf_to_crlf_split_across_chunks_preserves_crlf() {
        let mut previous_cr = false;
        assert_eq!(convert_lf_to_crlf(b"one\r", &mut previous_cr), b"one\r");
        assert!(previous_cr);
        assert_eq!(
            convert_lf_to_crlf(b"\ntwo\n", &mut previous_cr),
            b"\ntwo\r\n"
        );
        assert!(!previous_cr);
    }

    #[test]
    fn convert_lf_to_crlf_sets_state_for_trailing_cr() {
        let mut previous_cr = false;
        assert_eq!(convert_lf_to_crlf(b"x\r", &mut previous_cr), b"x\r");
        assert!(previous_cr);
    }

    #[test]
    fn convert_lf_to_crlf_leaves_non_ascii_bytes_untouched() {
        let mut previous_cr = false;
        assert_eq!(
            convert_lf_to_crlf("é\n".as_bytes(), &mut previous_cr),
            "é\r\n".as_bytes()
        );
    }

    #[test]
    fn is_default_background_color_only_matches_named_background() {
        assert!(is_default_background_color(Color::Named(
            NamedColor::Background
        )));
        assert!(!is_default_background_color(Color::Named(
            NamedColor::Foreground
        )));
        assert!(!is_default_background_color(Color::Indexed(0)));
    }

    #[test]
    fn is_app_chosen_exact_color_matches_spec_and_high_indexed() {
        assert!(is_app_chosen_exact_color(Color::Spec(Rgb {
            r: 1,
            g: 2,
            b: 3
        })));
        assert!(is_app_chosen_exact_color(Color::Indexed(16)));
        assert!(is_app_chosen_exact_color(Color::Indexed(255)));
        assert!(!is_app_chosen_exact_color(Color::Indexed(15)));
        assert!(!is_app_chosen_exact_color(Color::Named(NamedColor::Red)));
    }
}
