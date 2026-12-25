//! Temporary measurement, never committed.
use std::{path::Path, sync::Arc, time::Duration};
use editor::{Editor, DisplayPoint, display_map::DisplayRow, actions::Undo, SelectionEffects};
use fs::{FakeFs, Fs as _};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext, UpdateGlobal as _};
use language::{Point, rust_lang, Buffer, LanguageAwareStyling};
use project::Project;
use settings::{SettingsStore, AutosaveSetting};
use workspace::MultiWorkspace;

const F: &str = "/dir/a.rs";
fn file(n: usize) -> String {
    (0..n).map(|i| format!("fn function_{i}(value: usize) -> usize {{\n    let first_{i} = value + {i};\n    let second_{i} = first_{i} * 2;\n    first_{i} + second_{i}\n}}\n")).collect()
}
thread_local!(static DISPATCHER: gpui::TestDispatcher = gpui::TestDispatcher::new(0));
fn context() -> TestAppContext { TestAppContext::build(DISPATCHER.with(|d| d.clone()), None) }
struct Probe { fs: Arc<FakeFs>, editor: Entity<Editor>, buffer: Entity<Buffer>, project: Entity<Project> }

async fn probe<'a>(text: &str, cx: &'a mut TestAppContext) -> (Probe, &'a mut VisualTestContext) {
    cx.update(|cx| {
        assets::Assets.load_test_fonts(cx);
        let store = SettingsStore::test(cx);
        cx.set_global(store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        SettingsStore::update_global(cx, |s, cx| s.update_user_settings(cx, |s| {
            s.workspace.autosave = Some(AutosaveSetting::AfterDelay { milliseconds: 500.into() });
        }));
    });
    let fs = FakeFs::new(cx.executor());
    fs.create_dir(Path::new("/dir/.git")).await.unwrap();
    fs.insert_file(F, text.as_bytes().to_vec()).await;
    fs.set_head_and_index_for_repo(Path::new("/dir/.git"), &[("a.rs", text.to_string())]);
    let project = Project::test(fs.clone(), [Path::new("/dir")], cx).await;
    project.read_with(cx, |p, _| p.languages().add(rust_lang()));
    let (mw, cx) = cx.add_window_view(|w, cx| MultiWorkspace::test_new(project.clone(), w, cx));
    let ws = mw.read_with(cx, |m, _| m.workspace().clone());
    let item = ws.update_in(cx, |ws, w, cx| ws.open_abs_path(F.into(), Default::default(), w, cx)).await.unwrap();
    let editor = item.downcast::<Editor>().unwrap();
    cx.run_until_parked();
    let buffer = editor.read_with(cx, |e, cx| e.buffer().read(cx).as_singleton().unwrap());
    (Probe { fs, editor, buffer, project }, cx)
}

impl Probe {
    fn place(&self, top: f64, cursor: u32, cx: &mut VisualTestContext) {
        self.editor.update_in(cx, |e, w, cx| {
            e.change_selections(SelectionEffects::no_scroll(), w, cx, |s| s.select_ranges([Point::new(cursor, 4)..Point::new(cursor, 4)]));
            e.set_scroll_position(gpui::point(0., top), w, cx);
        });
        cx.run_until_parked();
    }
    fn view(&self, cx: &mut VisualTestContext) -> (f64, String, String, usize) {
        self.editor.update_in(cx, |e, w, cx| {
            let s = e.snapshot(w, cx);
            let top = e.scroll_position(cx).y;
            let line = |row: u32| { let b = s.buffer_snapshot(); let l = b.line_len(multi_buffer::MultiBufferRow(row)); b.text_for_range(Point::new(row,0)..Point::new(row,l)).collect::<String>() };
            let p = DisplayPoint::new(DisplayRow(top as u32), 0).to_point(&s);
            let c = e.selections.newest::<Point>(&s.display_snapshot).head();
            let folds = s.folds_in_range(multi_buffer::MultiBufferOffset(0)..s.buffer_snapshot().len()).count();
            (top, line(p.row), format!("{}:{} {}", c.row, c.column, line(c.row)), folds)
        })
    }
    async fn write(&self, text: &str) { self.fs.write(Path::new(F), text.as_bytes()).await.unwrap(); }
    fn state(&self, cx: &mut VisualTestContext) -> (bool, bool) { self.buffer.read_with(cx, |b, _| (b.is_dirty(), b.has_conflict())) }
    fn text(&self, cx: &mut VisualTestContext) -> String { self.buffer.read_with(cx, |b, _| b.text()) }
    fn disk(&self) -> String { String::from_utf8(self.fs.read_file_sync(F).unwrap()).unwrap() }
}

async fn positions() {
    let base = file(400);
    let lines: Vec<&str> = base.lines().collect();
    let join = |v: Vec<String>| v.join("\n") + "\n";
    let own = |r: std::ops::Range<usize>| lines[r].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let rewritten = |n: usize| (0..n).map(|i| format!("    // rewritten line {i}")).collect::<Vec<_>>();
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("insert 20 above", vec![join([rewritten(20), own(0..2000)].concat())]),
        ("insert 20 below", vec![join([own(0..1500), rewritten(20), own(1500..2000)].concat())]),
        ("insert 5 on screen above cursor", vec![join([own(0..1003), rewritten(5), own(1003..2000)].concat())]),
        ("replace 100 lines around the top 1:1", vec![join([own(0..950), rewritten(100), own(1050..2000)].concat())]),
        ("replace 100 lines, top at 10th", vec![join([own(0..990), rewritten(100), own(1090..2000)].concat())]),
        ("reindent whole file", vec![join(own(0..2000).into_iter().map(|l| format!("  {l}")).collect())]),
        ("replace everything", vec![join(rewritten(2000))]),
        ("truncate, then same + 1 line", vec![String::new(), join([own(0..2000), rewritten(1)].concat())]),
        ("half, then all", vec![join(own(0..500)), base.clone()]),
    ];
    for (name, steps) in cases {
        let mut cx = context();
        let (p, cx) = probe(&base, &mut cx).await;
        p.editor.update_in(cx, |e, w, cx| e.fold_ranges(vec![Point::new(1005,38)..Point::new(1008,20)], false, w, cx));
        p.place(1000., 1002, cx);
        let before = p.view(cx);
        for s in &steps { p.write(s).await; cx.executor().advance_clock(Duration::from_millis(150)); cx.run_until_parked(); }
        if name.starts_with("trunc") { cx.executor().advance_clock(Duration::from_secs(2)); cx.run_until_parked(); }
        let after = p.view(cx);
        println!("== {name}\n   before {before:?}\n   after  {after:?} {:?}", p.state(cx));
        for _ in 0..(if name.starts_with("trunc") && true {1} else {steps.len()}) { p.editor.update_in(cx, |e, w, cx| e.undo(&Undo, w, cx)); cx.run_until_parked(); }
        println!("   undone {:?} text==base {}", p.view(cx), p.text(cx) == base);
        cx.executor().advance_clock(Duration::from_secs(2)); cx.run_until_parked();
        println!("   disk==base {} {:?}", p.disk() == base, p.state(cx));
    }
}

async fn recreate() {
    for (name, atomic) in [("delete, 300 ms, create", false), ("temp + rename", true)] {
        let base = file(400);
        let new = base.replace("function_3(", "renamed(");
        let mut cx = context();
        let (p, cx) = probe(&base, &mut cx).await;
        p.place(1000., 1002, cx);
        let before = p.view(cx);
        if atomic {
            p.fs.write(Path::new("/dir/a.tmp"), new.as_bytes()).await.unwrap();
            p.fs.rename(Path::new("/dir/a.tmp"), Path::new(F), fs::RenameOptions{overwrite:true,..Default::default()}).await.unwrap();
        } else {
            p.fs.remove_file(Path::new(F), Default::default()).await.unwrap();
            cx.executor().advance_clock(Duration::from_millis(300)); cx.run_until_parked();
            println!("   while deleted {:?} {:?}", p.view(cx), p.state(cx));
            p.write(&new).await;
        }
        cx.executor().advance_clock(Duration::from_millis(300)); cx.run_until_parked();
        println!("== {name}\n   before {before:?}\n   after {:?} {:?} text==new {}", p.view(cx), p.state(cx), p.text(cx)==new);
    }
}

async fn typing_race() {
    let arg = |i: usize| std::env::args().nth(i).unwrap().parse::<usize>().unwrap();
    for (name, touch) in [("agent changes line 3", false), ("agent writes the same text", true)].into_iter().skip(arg(4)).take(1) {
        let mut out = String::new();
        for k in arg(2)..arg(3) {
            let base = file(20);
            let new = if touch { base.clone() } else { base.replace("function_3(", "renamed(") };
            let mut cx = context();
            let (p, cx) = probe(&base, &mut cx).await;
            p.place(0., 60, cx);
            p.fs.pause_events();
            p.write(&new).await;
            p.fs.unpause_events_and_flush();
            let mut left = k;
            while left > 0 { if !cx.executor().tick() && !cx.executor().dispatcher().as_test().unwrap().advance_clock_to_next_timer() { break; } left -= 1; }
            let had_new = p.text(cx) == new && !touch;
            let mtime_new = p.buffer.read_with(cx, |b, _| b.saved_mtime() != b.file().unwrap().disk_state().mtime());
            p.editor.update_in(cx, |e, w, cx| e.handle_input("TYPED", w, cx));
            cx.run_until_parked();
            let typed = p.text(cx).contains("TYPED"); let agent = p.text(cx).contains("renamed(");
            let (d, c) = p.state(cx);
            cx.executor().advance_clock(Duration::from_secs(3)); cx.run_until_parked();
            let disk = p.disk();
            out += &format!("   k={k} reloaded_before={had_new} known_newer={mtime_new} buffer: typed={typed} agent={agent} dirty={d} conflict={c} | disk typed={} agent={}\n", disk.contains("TYPED"), disk.contains("renamed("));
        }
        eprintln!("done");
        println!("== typing during reload: {name}\n{out}");
    }
}

fn frame(p: &Probe, cx: &mut VisualTestContext) -> (usize, usize, usize, usize, f64) {
    p.editor.update_in(cx, |e, w, cx| {
        let s = e.snapshot(w, cx);
        let style = e.style(cx).clone();
        let (mut plain, mut colored) = (0, 0);
        let top = e.scroll_position(cx).y;
        for chunk in s.highlighted_chunks(DisplayRow(top as u32)..DisplayRow(top as u32 + 40), LanguageAwareStyling{tree_sitter:true,diagnostics:true}, &style) {
            if chunk.style.is_some_and(|s| s.color.is_some()) { colored += chunk.text.len() } else { plain += chunk.text.trim().len() }
        }
        let b = s.buffer_snapshot();
        let hunks = b.diff_hunks_in_range(multi_buffer::MultiBufferOffset(0)..b.len()).map(|h| h.row_range.end.0 - h.row_range.start.0).collect::<Vec<_>>();
        (b.len().0, colored, hunks.len(), hunks.iter().sum::<u32>() as usize, top)
    })
}

async fn film() {
    let base = file(400);
    let other = base.replace("value", "input").replace("second", "other");
    for name in ["edit one visible line", "edit whole file", "checkout"] {
        let mut cx = context();
        let (p, cx) = probe(&base, &mut cx).await;
        p.place(1000., 1002, cx);
        let new = if name == "edit one visible line" { base.replace("let first_202 = value", "let renamed: usize = value") } else { other.clone() };
        let mut frames = vec![frame(&p, cx)];
        p.write(&new).await;
        if name == "checkout" { p.fs.set_head_and_index_for_repo(Path::new("/dir/.git"), &[("a.rs", new.clone())]); }
        let start = cx.executor().now();
        loop {
            while cx.executor().tick() { let f = frame(&p, cx); if frames.last() != Some(&f) { frames.push(f); println!("   +{:?} {:?}", cx.executor().now()-start, f);} }
            if cx.executor().now()-start > Duration::from_secs(2) || !cx.executor().dispatcher().as_test().unwrap().advance_clock_to_next_timer() { break; }
        }
        println!("== film {name}: (len, colored, hunks, hunk rows, top) first {:?}", frames[0]);
    }
}

async fn speed() {
    use std::time::Instant;
    for n in [400usize, 10_000] {
        let base = file(n);
        for (name, new) in [
            ("reindent", base.lines().map(|l| format!("  {l}\n")).collect::<String>()),
            ("append", format!("{base}// one more\n")),
        ] {
            {
                // The buffer alone, without an editor.
                let mut cx = context();
                cx.update(|cx| { let store = SettingsStore::test(cx); cx.set_global(store); });
                let b = cx.new(|cx| Buffer::local(base.clone(), cx).with_language(rust_lang(), cx));
                cx.run_until_parked();
                let list = if std::env::var("OLD").is_ok() { language::text_diff(&base, &new) } else { b.read_with(&cx, |b, cx| b.diff(new.clone(), cx)).await.edits };
                let t = Instant::now();
                b.update(&mut cx, |b, cx| { b.edit(list, None, cx); });
                print!("[buffer alone {:?}] ", t.elapsed());
            }
            let mut cx = context();
            let (p, cx) = probe(&base, &mut cx).await;
            p.place(n as f64 * 2.5, n as u32 * 5 / 2 + 2, cx);
            let t = Instant::now();
            let old = std::env::var("OLD").is_ok();
            let list = if old { language::text_diff(&base, &new) } else { p.buffer.read_with(cx, |b, cx| b.diff(new.clone(), cx)).await.edits };
            let diff_time = t.elapsed();
            let edits = list.len();
            let t = Instant::now();
            p.buffer.update(cx, |b, cx| { b.edit(list, None, cx); });
            let apply = t.elapsed();
            let t = Instant::now();
            p.view(cx);
            let snap = t.elapsed();
            let t = Instant::now();
            cx.run_until_parked();
            println!("{name} {} lines {} KB: diff(bg) {diff_time:?} edits {edits} | apply(fg) {apply:?} | snapshot(fg) {snap:?} | rest(all threads) {:?} {}", n*5, base.len()/1024, t.elapsed(), p.text(cx) == new);
        }
    }
}

async fn storm() {
    use std::{cell::Cell, rc::Rc, time::Instant};
    for (files, open, writes) in [(1usize, 1usize, 50usize), (500, 30, 1), (5000, 30, 1)] {
        let base = file(100);
        let mut cx = context();
        let (p, cx) = probe(&base, &mut cx).await;
        let name = |i: usize| format!("/dir/f{i}.rs");
        for i in 0..files { p.fs.insert_file(name(i), base.clone().into_bytes()).await; }
        cx.run_until_parked();
        let (reloaded, reparsed, edited) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut buffers = vec![];
        for i in 0..open {
            let b = p.project.update(cx, |pr, cx| pr.open_local_buffer(name(i), cx)).await.unwrap();
            let (r, q, e) = (reloaded.clone(), reparsed.clone(), edited.clone());
            cx.update(|_, cx| cx.subscribe(&b, move |_, ev, _| match ev {
                language::BufferEvent::Reloaded => r.set(r.get()+1),
                language::BufferEvent::Reparsed => q.set(q.get()+1),
                language::BufferEvent::Edited { .. } => e.set(e.get()+1),
                _ => {}
            }).detach());
            buffers.push(b);
        }
        cx.run_until_parked();
        let metadata = p.fs.metadata_call_count();
        let t = Instant::now();
        for w in 0..writes {
            p.fs.pause_events();
            for i in 0..files { p.fs.write(Path::new(&name(i)), base.replace("value", &format!("v{w}")).as_bytes()).await.unwrap(); }
            p.fs.unpause_events_and_flush();
            cx.executor().advance_clock(Duration::from_millis(100));
        }
        let start = cx.executor().now();
        cx.run_until_parked();
        println!("files {files} open {open} writes {writes}: wall {:?} reloaded {} edited {} reparsed {} metadata calls {} now-clean {} virtual {:?}", t.elapsed(), reloaded.get(), edited.get(), reparsed.get(), p.fs.metadata_call_count()-metadata, buffers.iter().all(|b| b.read_with(cx, |b,_| !b.is_dirty() && b.text().contains(&format!("v{}", writes-1)))), cx.executor().now()-start);
    }
}

async fn git() {
    use std::time::Instant;
    let run = |dir: &Path, c: &str| { let o = std::process::Command::new("sh").arg("-c").arg(c).current_dir(dir).output().unwrap(); if !o.status.success() { println!("!! {c}: {}", String::from_utf8_lossy(&o.stderr)); } };
    let many: usize = std::env::args().nth(2).unwrap().parse().unwrap();
    for worktree in [std::env::args().nth(3).is_some()] {
    let tmp = tempfile::tempdir().unwrap();
    let main = tmp.path().canonicalize().unwrap().join("r");
    std::fs::create_dir_all(main.join("d")).unwrap();
    let base = file(400);
    let other = base.replace("value", "input").replace("second", "other");
    let write = |t: &str, w: &str| { for i in 0..many { std::fs::write(main.join(format!("d/f{i}")), format!("{w} {i}\n")).unwrap(); } std::fs::write(main.join("a.rs"), t).unwrap(); };
    run(&main, "git init -q -b main . && git config user.name t && git config user.email a@b.c && git config commit.gpgsign false");
    write(&base, "one"); run(&main, "git add -A && git commit -qm one && git checkout -qb other");
    write(&other, "two"); run(&main, "git commit -qam two && git checkout -q main && git checkout -qb feat");
    for i in 0..4 { std::fs::write(main.join("a.rs"), base.replace(&format!("fn function_{}(", 100 + i * 50), &format!("fn renamed_{i}("))).unwrap(); run(&main, "git commit -qam c"); }
    run(&main, "git checkout -q main && echo m > m.txt && git add m.txt && git commit -qm m");
    let root = if worktree { run(&main, "git worktree add -q --detach ../wt main"); tmp.path().canonicalize().unwrap().join("wt") } else { main.clone() };
    let mut cx = context();
    cx.executor().allow_parking();
    cx.update(|cx| { let store = SettingsStore::test(cx); cx.set_global(store); theme_settings::init(theme::LoadThemes::JustBase, cx); release_channel::init(semver::Version::new(0,0,0), cx); });
    let fs = fs::RealFs::new(None, cx.executor());
    let project = Project::test(fs, [root.as_path()], &mut cx).await;
    let buffer = project.update(&mut cx, |p, cx| p.open_local_buffer(root.join("a.rs"), cx)).await.unwrap();
    let diff = project.update(&mut cx, |p, cx| p.open_uncommitted_diff(buffer.clone(), cx)).await.unwrap();
    let state = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let b = buffer.read(cx); let s = b.text_snapshot();
            let hunks = diff.read(cx).snapshot(cx).hunks(&s).map(|h| (h.range.end.row - h.range.start.row, h.diff_base_byte_range.len(), format!("{:?}", h.secondary_status))).collect::<Vec<_>>();
            (s.len(), hunks)
        })
    };
    let settle = |cx: &mut TestAppContext, ms: u64, print: Option<Instant>| {
        let start = Instant::now(); let epoch = start; let virtual_epoch = cx.executor().now(); let mut last = state(cx); let mut n = 0; let mut busiest = Duration::ZERO;
        while start.elapsed() < Duration::from_millis(ms) {
            std::thread::sleep(Duration::from_millis(1));
            let t = Instant::now();
            cx.executor().advance_clock(epoch.elapsed().saturating_sub(cx.executor().now() - virtual_epoch));
            cx.run_until_parked();
            busiest = busiest.max(t.elapsed());
            let now = state(cx);
            if now != last { n += 1; if let Some(p) = print { println!("     {:7.1} ms {:?}", p.elapsed().as_secs_f64()*1000., now); } last = now; }
        }
        (n, busiest)
    };
    settle(&mut cx, 1500, None);
    let sha = if worktree { "--detach other" } else { "other" };
    let back = if worktree { "--detach main" } else { "main" };
    for c in [format!("git checkout -q {sha}"), format!("git checkout -q {back}"), "echo zz >> a.rs".into(), "git stash -q".into(), "git stash pop -q".into(), "git commit -qam z".into(), "git reset -q --hard HEAD~1".into(), "git checkout -q --detach feat".into(), "git rebase -q main".into()] {
        println!("  == worktree={worktree} files={many} {c}: before {:?}", state(&mut cx));
        let t = Instant::now();
        let mut child = std::process::Command::new("sh").arg("-c").arg(format!("s=$(date +%s%N); {c}; echo \"     git took $((($(date +%s%N)-s)/1000000)) ms\"")).current_dir(&root).spawn().unwrap();
        let r = settle(&mut cx, if many > 0 && c.contains("checkout") { 9000 } else { 1500 }, Some(t));
        child.wait().unwrap();
        println!("     states {} longest task {:?}", r.0, r.1);
    }
    }
}

fn main() {
    let which = std::env::args().nth(1).unwrap_or_default();
    let run = |f: std::pin::Pin<Box<dyn Future<Output = ()>>>| gpui::ForegroundExecutor::new(Arc::new(DISPATCHER.with(|d| d.clone()))).block_test(f);
    match which.as_str() {
        "positions" => run(Box::pin(positions())),
        "git" => run(Box::pin(git())),
        "speed" => run(Box::pin(speed())),
        "storm" => run(Box::pin(storm())),
        "recreate" => run(Box::pin(recreate())),
        "race" => run(Box::pin(typing_race())),
        _ => run(Box::pin(film())),
    }
}
