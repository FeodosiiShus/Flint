use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, rc::Rc, sync::{Arc, atomic::AtomicUsize}, time::Instant};
use bench_metrics::{HardwareCounter, HardwareEvent, MetricScope};
use criterion::measurement::Measurement as _;
use fs::{Fs, RealFs};
use gpui::{AppContext as _, BenchAppContext, UpdateGlobal as _, Entity, Task, App, Focusable as _};
use settings::SettingsStore;
use worktree::{Worktree, WorktreeId, Event};
use workspace::{AppState, WorkspaceStore, Workspace};
use client::{Client, UserStore};
use db::{AppDatabase, kvp::KeyValueStore};
use http_client::{BlockedHttpClient, HttpClientWithUrl};
use language::LanguageRegistry;
use node_runtime::NodeRuntime;
use session::{AppSession, Session};

type Cx = BenchAppContext<'static, 'static>;

fn leaf(d: usize) -> String {
    format!("src/pkg{:02}/src/module{:02}/impl/detail/leaf{:03}", d % 20, (d / 20) % 20, d / 400)
}
fn generate(root: &Path, files: usize) {
    for f in 0..files {
        let dir = root.join(leaf(f / 10));
        if f % 10 == 0 { std::fs::create_dir_all(&dir).unwrap(); }
        std::fs::write(dir.join(format!("component_{f}.ts")), b"export {}\n").unwrap();
    }
    std::fs::write(root.join(".gitignore"), "target\n").unwrap();
}
fn start() -> Cx {
    let mut app = BenchAppContext::without_bencher(gpui::bench_platform(None, gpui_platform::bench_text_system()));
    app.update(|cx| {
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        settings::init(cx);
        SettingsStore::update_global(cx, |s, cx| { s.set_user_settings(r#"{"cursor_blink": false}"#, cx).result().unwrap(); });
        assets::Assets.load_test_fonts(cx);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        cx.set_reduce_motion(true);
    });
    app
}
fn wait<T: 'static>(task: Task<T>, app: &Cx) -> T {
    let out = Rc::new(RefCell::new(None));
    app.foreground_executor().spawn({ let out = out.clone(); async move { *out.borrow_mut() = Some(task.await); } }).detach();
    app.run_until(|| out.borrow_mut().take())
}
fn cpu(who: libc::c_int) -> f64 { unsafe { let mut u: libc::rusage = std::mem::zeroed(); libc::getrusage(who, &mut u); (u.ru_utime.tv_sec + u.ru_stime.tv_sec) as f64 * 1e3 + (u.ru_utime.tv_usec + u.ru_stime.tv_usec) as f64 / 1e3 } }
struct Meter { all: Option<HardwareCounter>, fg: Option<HardwareCounter> }
impl Meter {
    fn new() -> Self {
        let open = |scope| HardwareCounter::new(HardwareEvent::Instructions, scope).map_err(|e| eprintln!("{e:#}")).ok();
        Self { all: open(MetricScope::Process), fg: open(MetricScope::CallingThread) }
    }
    fn run<R>(&self, name: &str, f: impl FnOnce() -> R) -> R {
        let (p, th) = (cpu(libc::RUSAGE_SELF), cpu(libc::RUSAGE_THREAD));
        let a = self.all.as_ref().map(|c| c.start()); let b = self.fg.as_ref().map(|c| c.start());
        let t = Instant::now();
        let profiled = std::env::var("PROFILE").is_ok_and(|p| p == name);
        let control = |state: &str| { std::process::Command::new("callgrind_control").args(["-i", state, &std::process::id().to_string()]).status().unwrap(); };
        if profiled { control("on"); }
        let r = f();
        if profiled { control("off"); std::process::Command::new("callgrind_control").args(["-d", &std::process::id().to_string()]).status().unwrap(); std::process::exit(0); }
        let wall = t.elapsed();
        let a = self.all.as_ref().zip(a).map(|(c, a)| c.end(a) / 1e6); let b = self.fg.as_ref().zip(b).map(|(c, a)| c.end(a) / 1e6);
        let _ = (a, b);
        println!("{name}: wall {:.0} ms, cpu {:.0} ms, foreground cpu {:.1} ms", wall.as_secs_f64() * 1e3, cpu(libc::RUSAGE_SELF) - p, cpu(libc::RUSAGE_THREAD) - th);
        r
    }
}
fn scan(files: usize) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("project");
    std::fs::create_dir(&root).unwrap();
    generate(&root, files);
    if std::env::var("NO_GIT").is_err() { std::process::Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap(); }
    let mut app = start();
    let fs = app.update(|cx| RealFs::new(None, cx.background_executor().clone()));
    let meter = Meter::new();
    let seen = Rc::new(Cell::new(0usize));
    let tree: Entity<Worktree> = meter.run("initial scan", || {
        let task = app.update(|cx| { let root = root.clone(); let fs: Arc<dyn Fs> = fs.clone();
            cx.spawn(async move |cx| Worktree::local(root, true, fs, Arc::new(AtomicUsize::new(0)), true, WorktreeId::from_proto(1), cx).await.unwrap()) });
        let tree = wait(task, &app);
        app.update(|cx| { let seen = seen.clone(); cx.subscribe(&tree, move |_, e, _| if let Event::UpdatedEntries(c) = e { seen.set(seen.get() + c.len()) }).detach(); });
        let done = app.update(|cx| { let done = tree.read(cx).as_local().unwrap().scan_complete(); cx.background_spawn(done) });
        wait(done, &app);
        tree
    });
    println!("entries {}", app.read(|cx| tree.read(cx).entry_count()));
    let settle = |app: &mut Cx| { std::thread::sleep(std::time::Duration::from_millis(500)); app.settle(); };
    settle(&mut app);
    seen.set(0);
    let changed = 2000.min(files / 10);
    meter.run(&format!("change {changed} files"), || {
        for d in 0..changed { std::fs::write(root.join(leaf(d)).join(format!("component_{}.ts", d * 10)), b"export { x }\n").unwrap(); }
        app.run_until(|| (seen.get() >= changed).then_some(()));
    });
    settle(&mut app); seen.set(0);
    meter.run("rename src", || {
        std::fs::rename(root.join("src"), root.join("src2")).unwrap();
        app.run_until(|| (seen.get() >= 2 * files).then_some(()));
    });
    settle(&mut app); println!("entries {}", app.read(|cx| tree.read(cx).entry_count())); seen.set(0);
    meter.run("ignore src2", || {
        std::fs::write(root.join(".gitignore"), "src2\n").unwrap();
        app.run_until(|| (seen.get() >= files).then_some(()));
    });
    settle(&mut app); seen.set(0);
    meter.run("remove src2", || {
        std::fs::rename(root.join("src2"), dir.path().join("gone")).unwrap();
        app.run_until(|| (seen.get() >= files).then_some(()));
    });
}
fn app_state(app: &mut Cx) -> Arc<AppState> {
    let d = tempfile::tempdir().unwrap().keep();
    paths::set_custom_data_dir(&d.to_string_lossy());
    app.update(|cx| cx.set_global(AppDatabase::new()));
    let session = app.update(|cx| { let store = KeyValueStore::global(cx); cx.background_spawn(Session::new("p".to_string(), store)) });
    let session = wait(session, app);
    app.update(|cx: &mut App| {
        let fs = RealFs::new(None, cx.background_executor().clone());
        <dyn Fs>::set_global(fs.clone(), cx);
        let client = Client::new(Arc::new(HttpClientWithUrl::new(Arc::new(BlockedHttpClient), "", None)));
        let state = Arc::new(AppState {
            languages: Arc::new(LanguageRegistry::new(cx.background_executor().clone())),
            user_store: cx.new(|cx| UserStore::new(client.clone(), cx)), client,
            workspace_store: cx.new(|_| WorkspaceStore::default()), fs,
            build_window_options: |_, _| Default::default(), node_runtime: NodeRuntime::unavailable(),
            session: cx.new(|cx| AppSession::new(session, cx)),
        });
        workspace::init(state.clone(), cx); AppState::set_global(state.clone(), cx);
        project_panel::init(cx);
        state
    })
}
fn panel(files: usize) {
    let dir = tempfile::tempdir().unwrap();
    let root: PathBuf = dir.path().canonicalize().unwrap().join("project");
    std::fs::create_dir(&root).unwrap();
    generate(&root, files);
    std::process::Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap();
    for args in [vec!["add", "-A"], vec!["-c", "user.name=a", "-c", "user.email=a@b", "commit", "-qm", "x"]] { std::process::Command::new("git").args(args).current_dir(&root).status().unwrap(); }
    let mut app = start();
    let state = app_state(&mut app);
    let mut window = app.add_empty_window();
    let meter = Meter::new();
    let project = app.update(|cx| project::Project::local(state.client.clone(), state.node_runtime.clone(), state.user_store.clone(), state.languages.clone(), state.fs.clone(), None, project::LocalProjectFlags { init_worktree_trust: false, ..Default::default() }, cx));
    let workspace = window.update(|window, cx| cx.new(|cx| Workspace::new(None, project.clone(), state.clone(), window, cx)));
    let load = window.update(|window, cx| { let w = workspace.downgrade(); window.spawn(cx, async move |cx| project_panel::ProjectPanel::load(w, cx.clone()).await.unwrap()) });
    let panel = wait(load, &app);
    window.update(|window, cx| { let p = panel.clone(); window.replace_root(cx, |_, _| Holder(p)); });
    meter.run("open project", || {
        let task = project.update(&mut app, |p, cx| p.find_or_create_worktree(&root, true, cx));
        let (tree, _) = wait(task, &app).unwrap();
        let done = app.update(|cx| { let done = tree.read(cx).as_local().unwrap().scan_complete(); cx.background_spawn(done) });
        wait(done, &app);
        app.settle();
        println!("entries {}", app.read(|cx| tree.read(cx).entry_count()));
    });
    window.update(|window, cx| { let h = panel.focus_handle(cx); window.focus(&h, cx); });
    app.settle();
    meter.run("expand all", || {
        window.update(|window, cx| window.dispatch_action(Box::new(project_panel::ExpandAllEntries), cx));
        app.settle();
    });
    for (name, delta) in [("scroll 20 frames", 60.), ("scroll 20 frames with a selection", 60.)] {
        if name.contains("selection") {
            window.update(|window, cx| window.dispatch_action(Box::new(menu::SelectFirst), cx)); app.settle();
            window.update(|window, cx| window.dispatch_action(Box::new(menu::SelectNext), cx)); app.settle();
        }
        meter.run(name, || for _ in 0..20 {
            window.update(|window, cx| { window.dispatch_event(gpui::PlatformInput::ScrollWheel(gpui::ScrollWheelEvent { position: gpui::point(gpui::px(60.), gpui::px(300.)), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-delta))), ..Default::default() }), cx); });
            app.draw_scheduled_frames();
        });
        app.settle();
    }
    if std::env::var("SELECT").is_ok() {
        for (name, in_place) in [("in place", true), ("by rename", false)] {
            window.update(|window, cx| { let h = panel.focus_handle(cx); window.focus(&h, cx); }); app.settle();
            window.update(|window, cx| window.dispatch_action(Box::new(menu::SelectLast), cx)); app.settle();
            let selected = |app: &Cx| app.read(|cx| panel.read(cx).selected_entry(cx).map(|(_, e)| (e.path.clone(), e.id)));
            println!("selected before: {:?}", selected(&app));
            let path = root.join(".gitignore");
            if in_place { std::fs::write(&path, "target\nx\n").unwrap(); } else { std::fs::write(root.join(".gitignore.tmp"), "target\ny\n").unwrap(); std::fs::rename(root.join(".gitignore.tmp"), &path).unwrap(); }
            let end = Instant::now() + std::time::Duration::from_millis(800);
            while Instant::now() < end { app.settle(); std::thread::sleep(std::time::Duration::from_millis(5)); }
            println!("selected after a save {name}: {:?}", selected(&app));
        }
        return;
    }
    let notified = Rc::new(Cell::new(0usize));
    app.update(|cx| { let n = notified.clone(); cx.observe(&panel, move |_, _| n.set(n.get() + 1)).detach(); });
    let frames = |what: &str| { println!("  {what}: frames {}, panel notified {}", FRAMES.swap(0, std::sync::atomic::Ordering::SeqCst), notified.take()); };
    std::thread::sleep(std::time::Duration::from_millis(500)); app.settle(); frames("before");
    meter.run("one new file", || { std::fs::write(root.join("src/one"), "x").unwrap(); let end = Instant::now() + std::time::Duration::from_millis(900); while Instant::now() < end { app.settle(); std::thread::sleep(std::time::Duration::from_millis(5)); } });
    frames("one new file");
    meter.run("100 new files", || { for i in 0..100 { std::fs::write(root.join("src").join(format!("burst{i}")), "x").unwrap(); std::thread::sleep(std::time::Duration::from_millis(10)); app.settle(); }
        let end = Instant::now() + std::time::Duration::from_millis(1200); while Instant::now() < end { app.settle(); std::thread::sleep(std::time::Duration::from_millis(5)); } });
    frames("100 new files");
    let gaps = Rc::new(RefCell::new((Instant::now(), 0f64, 0usize)));
    app.update(|cx| { let g = gaps.clone(); cx.observe(&panel, move |_, _| { let mut g = g.borrow_mut(); let gap = g.0.elapsed().as_secs_f64(); g.0 = Instant::now(); g.1 = g.1.max(gap); g.2 += 1; }).detach(); });
    let writer = std::thread::spawn({ let root = root.clone(); move || { let end = Instant::now() + std::time::Duration::from_secs(6); let mut i = 0; while Instant::now() < end { std::fs::write(root.join("src").join(format!("stream{i}")), "x").unwrap(); i += 1; std::thread::sleep(std::time::Duration::from_millis(5)); } i } });
    *gaps.borrow_mut() = (Instant::now(), 0., 0);
    meter.run("6 s of new files", || { let timer = app.update(|cx| cx.background_executor().timer(std::time::Duration::from_secs(6))); wait(app.update(|cx| cx.background_spawn(timer)), &app); });
    { let g = gaps.borrow(); println!("  6 s of new files: updates {}, longest wait {:.0} ms", g.2, g.1.max(g.0.elapsed().as_secs_f64()) * 1e3); }
    writer.join().unwrap(); app.settle();
    meter.run("20 external edits", || for i in 0..20 {
        std::fs::write(root.join(leaf(i)).join(format!("component_{}.ts", i * 10)), format!("changed {i}\n")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        app.settle();
    });
    notified.take(); FRAMES.swap(0, std::sync::atomic::Ordering::SeqCst);
    for (name, in_place) in [("20 saves in place", true), ("20 saves by rename", false), ("20 saves by rename again", false)] {
        meter.run(name, || for i in 0..20 {
            let path = root.join(leaf(i)).join(format!("component_{}.ts", i * 10));
            let text = format!("saved {name} {i}\n");
            if in_place { std::fs::write(&path, text).unwrap(); } else { let tmp = path.with_extension("tmp"); std::fs::write(&tmp, text).unwrap(); std::fs::rename(&tmp, &path).unwrap(); }
            let end = Instant::now() + std::time::Duration::from_millis(400);
            while Instant::now() < end { app.settle(); std::thread::sleep(std::time::Duration::from_millis(5)); }
        });
        frames(name);
    }
    meter.run("20 external changes", || for i in 0..20 {
        std::fs::write(root.join("src").join(format!("new{i}")), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        app.settle();
    });
}
static FRAMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct Holder(Entity<project_panel::ProjectPanel>);
impl gpui::Render for Holder {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement { FRAMES.fetch_add(1, std::sync::atomic::Ordering::SeqCst); use gpui::{ParentElement as _, Styled as _}; gpui::div().size_full().child(self.0.clone()) }
}
fn main() {
    let mut a = std::env::args().skip(1);
    let what = a.next().unwrap(); let files = a.next().unwrap().parse().unwrap();
    if what == "scan" { scan(files) } else { panel(files) }
    std::process::exit(0);
}
