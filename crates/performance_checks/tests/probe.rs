//! LOCAL PROBE, not committed.
use std::{fmt::Write as _, sync::Arc, time::{Duration, Instant}};
use bench_metrics::{CountingAllocator, allocation_stats};
use editor::{Editor, EditorMode, SelectionEffects, display_map::{BlockPlacement, BlockProperties, BlockStyle, Crease, FoldPlaceholder}, scroll::Autoscroll};
use gpui::{AppContext as _, BenchAppContext, BenchWindowContext, Entity, Focusable as _, IntoElement as _, point};
use language::{Buffer, Diagnostic, DiagnosticEntry, DiagnosticSet, Language, LanguageServerId, Point, PointUtf16, language_settings::SoftWrap};
use multi_buffer::{MultiBuffer, MultiBufferOffset};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator::new(std::alloc::System);

fn cpu() -> Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}
fn live() -> f64 { allocation_stats().unwrap().live_bytes() as f64 / 1e6 }

struct P { app: BenchAppContext<'static, 'static>, window: BenchWindowContext<'static, 'static>, editor: Entity<Editor>, buffer: Entity<Buffer>, name: String }

#[derive(Default, Clone, Copy)]
struct S { input: f64, frame: f64, rest: f64, frames: usize, wall: f64 }

fn repeat() -> usize { std::env::var("N").ok().and_then(|n| n.parse().ok()).unwrap_or(5) }

impl P {
    fn new(name: &str, text: String, language: Option<Arc<Language>>, wrap: bool) -> P {
        let mut app = performance_checks::start_app();
        let mut window = app.add_empty_window();
        app.settle();
        let mem = live();
        let start = Instant::now(); let c0 = cpu();
        let buffer = app.new(|cx| { let mut b = Buffer::local(text, cx); b.set_sync_parse_timeout(Some(Duration::from_millis(1))); b });
        let c1 = cpu();
        if language.is_some() { buffer.update(&mut app, |b, cx| b.set_language(language, cx)); }
        let c2 = cpu();
        let content = app.new(|cx| MultiBuffer::singleton(buffer.clone(), cx));
        let editor = window.update(|window, cx| {
            let editor = window.replace_root(cx, |window, cx| {
                let mut e = Editor::new(EditorMode::full(), content, None, window, cx);
                e.set_soft_wrap_mode(if wrap { SoftWrap::EditorWidth } else { SoftWrap::None }, cx);
                e
            });
            window.focus(&editor.focus_handle(cx), cx);
            editor
        });
        app.draw_scheduled_frames();
        let first = start.elapsed(); let c3 = cpu();
        app.settle_and_hold_timers();
        println!("{name:<34} OPEN buffer {:.1} set_language {:.1} first_frame {:.1} | first wall {:.1} settled wall {:.1} main cpu {:.1} mem {:.1}MB", ms(c1-c0), ms(c2-c1), ms(c3-c2), ms(first), ms(start.elapsed()), ms(cpu()-c0), live()-mem);
        P { app, window, editor, buffer, name: name.into() }
    }
    fn op(&mut self, label: &str, mut f: impl FnMut(&mut Editor, usize, &mut gpui::Window, &mut gpui::Context<Editor>)) {
        self.op_n(label, repeat(), &mut f)
    }
    fn op_n(&mut self, label: &str, n: usize, f: &mut dyn FnMut(&mut Editor, usize, &mut gpui::Window, &mut gpui::Context<Editor>)) {
        if let Ok(only) = std::env::var("OP") && !only.split(',').any(|o| label.contains(o)) { return; }
        let mem = live();
        let mut all = vec![];
        for i in 0..n {
            let wall = Instant::now();
            let c0 = cpu();
            let e = self.editor.clone();
            self.window.update(|window, cx| e.update(cx, |e, cx| f(e, i, window, cx)));
            let c1 = cpu();
            let mut frames = self.app.draw_scheduled_frames() as usize;
            let c2 = cpu();
            for _ in 0..20 { self.app.run_until_idle_without_frames(); if !self.app.draw_scheduled_frames() { break } frames += 1; }
            all.push(S { input: ms(c1-c0), frame: ms(c2-c1), rest: ms(cpu()-c2), frames, wall: ms(wall.elapsed()) });
        }
        all.sort_by(|a, b| (a.input+a.frame+a.rest).total_cmp(&(b.input+b.frame+b.rest)));
        let m = all[all.len()/2]; let x = all[all.len()-1];
        println!("{:<34} {label:<18} input {:>8.2} frame {:>8.2} rest {:>8.2} total {:>9.2} frames {} wall {:>8.1} max {:>9.2} mem {:+.1}MB", self.name, m.input, m.frame, m.rest, m.input+m.frame+m.rest, m.frames, m.wall, x.input+x.frame+x.rest, live()-mem);
    }
    fn caret(&mut self, offset: usize) {
        let e = self.editor.clone();
        self.window.update(|window, cx| e.update(cx, |e, cx| {
            e.change_selections(SelectionEffects::scroll(Autoscroll::center()), window, cx, |s| s.select_ranges([MultiBufferOffset(offset)..MultiBufferOffset(offset)]));
        }));
        self.settle();
    }
    fn settle(&mut self) { for _ in 0..50 { self.app.run_until_idle_without_frames(); if !self.app.draw_scheduled_frames() { break } } }
    fn len(&mut self) -> usize { self.buffer.read_with(&self.app, |b, _| b.len()) }
    fn line_start(&mut self, row: u32) -> usize { self.buffer.read_with(&self.app, |b, _| b.point_to_offset(b.clip_point(Point::new(row, 40), language::Bias::Left))) }
    fn rows(&mut self) -> u32 { self.buffer.read_with(&self.app, |b, _| b.max_point().row) }
    fn typing(&mut self) {
        let rows = self.rows(); let len = self.len();
        let places = [("start", self.line_start(2)), ("mid", self.line_start(rows/2/8*8+2)), ("end", len)];
        for (place, offset) in places {
            if rows == 0 && place != "end" { let o = if place == "start" { 0 } else { len / 2 }; self.caret(o); } else { self.caret(offset); }
            self.op(&format!("type {place}"), |e, _, w, cx| e.handle_input("x", w, cx));
            self.op(&format!("enter {place}"), |e, _, w, cx| e.newline(&Default::default(), w, cx));
        }
    }
    fn moving(&mut self) {
        self.caret(0);
        let rows = self.rows();
        self.op("scroll", |e, i, w, cx| e.set_scroll_position(point(0., (i as f64 + 1.) * 3.), w, cx));
        self.op("scroll far", |e, i, w, cx| e.set_scroll_position(point(0., rows as f64 / 7. * (i % 7) as f64 + 5.), w, cx));
        self.op("to end/begin", |e, i, w, cx| if i % 2 == 0 { e.move_to_end(&Default::default(), w, cx) } else { e.move_to_beginning(&Default::default(), w, cx) });
        self.op("go to line", |e, i, w, cx| e.go_to_singleton_buffer_point(Point::new(rows / 5 * (i as u32 % 5) + 1, 0), w, cx));
        self.op("select all", |e, i, w, cx| if i % 2 == 0 { e.select_all(&Default::default(), w, cx) } else { e.move_to_beginning(&Default::default(), w, cx) });
        self.op_n("fold all", 1, &mut |e, _, w, cx| e.fold_all(&Default::default(), w, cx));
        self.op("type folded", |e, _, w, cx| e.handle_input("x", w, cx));
        self.op_n("unfold all", 1, &mut |e, _, w, cx| e.unfold_all(&Default::default(), w, cx));
    }
    fn replace_all(&mut self, needle: &'static str) {
        let text = self.buffer.read_with(&self.app, |b, _| b.text());
        let ranges: Vec<_> = text.match_indices(needle).map(|(i, m)| (MultiBufferOffset(i)..MultiBufferOffset(i+m.len()), "NEW")).collect();
        let label = format!("replace {}", ranges.len());
        self.op_n(&label, 1, &mut |e, _, w, cx| { let ranges = ranges.clone(); e.transact(w, cx, |e, _, cx| e.edit(ranges, cx)); });
        self.op_n("undo replace", 1, &mut |e, _, w, cx| { e.undo(&Default::default(), w, cx); });
    }
    fn agent(&mut self, typing: bool) {
        // every rewrite changes one line in 200
        let rounds = 6;
        for round in 0..rounds {
            let text = self.buffer.read_with(&self.app, |b, _| b.text());
            let mut new = String::with_capacity(text.len());
            for (i, line) in text.split_inclusive('\n').enumerate() { if i % 200 == round { new.push_str("// agent wrote this\n"); } new.push_str(line); }
            let task = self.buffer.update(&mut self.app, |b, cx| b.diff(new, cx));
            let diff = performance_checks::wait_for(task, &self.app);
            let buffer = self.buffer.clone();
            let mut diff = Some(diff);
            self.op_n(if typing { "agent rewrite+type" } else { "agent rewrite" }, 1, &mut |e, _, w, cx| {
                if typing { e.handle_input("y", w, cx); }
                let diff = diff.take().unwrap();
                buffer.update(cx, |b, cx| { b.apply_diff(diff, cx); });
            });
        }
    }
}
fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1e3 }

fn json() -> Arc<Language> {
    Arc::new(Language::new(grammars::load_config("json"), Some(tree_sitter_json::LANGUAGE.into())).with_queries(grammars::load_queries("json")).unwrap())
}
fn js() -> Arc<Language> {
    Arc::new(Language::new(grammars::load_config("javascript"), Some(tree_sitter_typescript::LANGUAGE_TSX.into())).with_queries(grammars::load_queries("javascript")).unwrap())
}
fn json_line(bytes: usize) -> String {
    let mut s = String::from("["); let mut i = 0;
    while s.len() < bytes { write!(s, "{{\"id\":{i},\"name\":\"item {i}\",\"tags\":[\"a\",\"b\"],\"ok\":true}},").unwrap(); i += 1; }
    s.push_str("null]"); s
}
fn js_line(bytes: usize) -> String {
    let mut s = String::new(); let mut i = 0;
    while s.len() < bytes { write!(s, "function f{i}(a,b){{var c=a+b*{i};return c>10?\"x{i}\":[c,{{k:a}}]}}").unwrap(); i += 1; }
    s
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let want = |name: &str| filter.split(',').any(|f| name.contains(f));
    for lines in [1_000usize, 50_000, 500_000] {
        for wrap in [false, true] {
            for lang in [true, false] {
                let name = format!("L{}k{}{}", lines / 1000, if wrap { "_wrap" } else { "" }, if lang { "_rust" } else { "_plain" });
                let make = |n: &str| P::new(n, performance_checks::source_text(lines, None), lang.then(performance_checks::rust_language), wrap);
                if want(&format!("{name}_type")) { make(&name).typing(); }
                if want(&format!("{name}_move")) { let mut p = make(&name); p.moving(); p.replace_all("value"); }
                if want(&format!("{name}_agent")) { let mut p = make(&name); p.caret(0); p.agent(false); p.agent(true); }
                if want(&format!("{name}_diag")) {
                    let mut p = make(&format!("{name}_diag"));
                    let step = (lines / 1000).max(1) as u32;
                    p.buffer.update(&mut p.app, |b, cx| {
                        let entries = (0..1000u32).map(|i| DiagnosticEntry::new(PointUtf16::new(i*step, 0)..PointUtf16::new(i*step, 6), Diagnostic { message: format!("problem {i}").into(), group_id: i as usize, is_primary: true, ..Default::default() }));
                        let set = DiagnosticSet::new(entries.collect::<Vec<_>>(), &b.snapshot());
                        b.update_diagnostics(LanguageServerId(0), set, cx);
                    });
                    p.settle(); p.typing();
                }
                if want(&format!("{name}_hunks")) {
                    let mut p = make(&format!("{name}_hunks"));
                    let base = performance_checks::source_text(lines, Some(40));
                    let diff = performance_checks::diff_against(base, &p.buffer.clone(), &mut p.app);
                    p.editor.update(&mut p.app, |e, cx| e.buffer().clone().update(cx, |b, cx| b.add_diff(diff, cx)));
                    p.settle(); p.typing();
                    p.editor.update(&mut p.app, |e, cx| e.buffer().clone().update(cx, |b, cx| b.set_all_diff_hunks_expanded(cx)));
                    p.settle(); p.name.push_str("_expanded"); p.typing();
                }
                if want(&format!("{name}_blocks")) {
                    let mut p = make(&format!("{name}_blocks"));
                    let step = (lines / 1000).max(1) as u32;
                    p.op_n("insert 1000 blocks", 1, &mut |e, _, _, cx| {
                        let snapshot = e.buffer().read(cx).snapshot(cx);
                        let blocks = (0..1000u32).map(|i| BlockProperties { placement: BlockPlacement::Below(snapshot.anchor_before(Point::new(i*step, 0))), height: Some(2), style: BlockStyle::Fixed, render: Arc::new(|_| gpui::Empty.into_any_element()), priority: 0 }).collect::<Vec<_>>();
                        e.insert_blocks(blocks, None, cx);
                    });
                    p.typing();
                }
                if want(&format!("{name}_folds")) {
                    let mut p = make(&format!("{name}_folds"));
                    let n = lines / 8;
                    p.op_n("fold every fn", 1, &mut |e, _, w, cx| {
                        let creases = (0..n as u32).map(|i| Crease::simple(Point::new(i*8+3, 20)..Point::new(i*8+5, 4), FoldPlaceholder::default())).collect();
                        e.fold_creases(creases, false, w, cx);
                    });
                    p.typing(); p.moving();
                }
                if want(&format!("{name}_cursors")) {
                    let mut p = make(&format!("{name}_cursors"));
                    let step = (lines / 1000).max(1) as u32;
                    p.op_n("1000 cursors", 1, &mut |e, _, w, cx| e.change_selections(SelectionEffects::no_scroll(), w, cx, |s| s.select_ranges((0..1000u32).map(|i| Point::new(i*step, 0)..Point::new(i*step, 0)))));
                    p.op("type cursors", |e, _, w, cx| e.handle_input("x", w, cx));
                    p.op("enter cursors", |e, _, w, cx| e.newline(&Default::default(), w, cx));
                    p.op("backspace cursors", |e, _, w, cx| e.backspace(&Default::default(), w, cx));
                }
            }
        }
    }
    for mb in [1usize, 5, 20] { for wrap in [false, true] { for kind in ["json", "js", "plain"] {
        let name = format!("ONE{mb}M_{kind}{}", if wrap { "_wrap" } else { "" });
        if !want(&name) { continue; }
        let text = if kind == "js" { js_line(mb * 1_000_000) } else { json_line(mb * 1_000_000) };
        let mut p = P::new(&name, text, match kind { "json" => Some(json()), "js" => Some(js()), _ => None }, wrap);
        p.typing();
        p.caret(0);
        p.op("scroll", |e, i, w, cx| e.set_scroll_position(point(0., (i as f64 + 1.) * 3.), w, cx));
        p.op("to end/begin", |e, i, w, cx| if i % 2 == 0 { e.move_to_end(&Default::default(), w, cx) } else { e.move_to_beginning(&Default::default(), w, cx) });
        p.op("move right", |e, _, w, cx| e.move_right(&Default::default(), w, cx));
        p.op("select all", |e, i, w, cx| if i % 2 == 0 { e.select_all(&Default::default(), w, cx) } else { e.move_to_beginning(&Default::default(), w, cx) });
    }}}
}
