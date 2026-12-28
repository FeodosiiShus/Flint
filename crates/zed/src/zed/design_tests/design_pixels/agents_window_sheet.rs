use fs::Fs as _;

use super::*;

const COMMITTED: &str = r#"use std::collections::HashMap;

pub struct Inventory {
    items: HashMap<String, u32>,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            items: HashMap::new(),
        }
    }

    pub fn add(&mut self, name: &str, count: u32) {
        let entry = self.items.entry(name.to_string()).or_insert(0);
        *entry = *entry + count;
    }

    pub fn count(&self, name: &str) -> u32 {
        match self.items.get(name) {
            Some(count) => *count,
            None => 0,
        }
    }

    pub fn total(&self) -> u32 {
        let mut total = 0;
        for count in self.items.values() {
            total = total + count;
        }
        total
    }
}
"#;

const CHANGED: &str = r#"use std::collections::{BTreeMap, HashMap};

pub struct Inventory {
    items: HashMap<String, u32>,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            items: HashMap::new(),
        }
    }

    pub fn add(&mut self, name: &str, count: u32) {
        *self.items.entry(name.to_string()).or_default() += count;
    }

    pub fn count(&self, name: &str) -> u32 {
        self.items.get(name).copied().unwrap_or_default()
    }

    pub fn total(&self) -> u32 {
        self.items.values().sum()
    }

    pub fn sorted(&self) -> BTreeMap<&str, u32> {
        self.items
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
            .collect()
    }
}
"#;

const CREATED: &str = r#"use crate::Inventory;

pub fn report(inventory: &Inventory) -> String {
    inventory
        .sorted()
        .iter()
        .map(|(name, count)| format!("{name}: {count}"))
        .collect::<Vec<_>>()
        .join("\n")
}
"#;

async fn add_code_changes(project: &mut Project, fs: &FakeFs) {
    let root = Path::new(PROJECT_ROOT);
    for (path, text) in [
        ("src/inventory.rs", CHANGED),
        ("src/report.rs", CREATED),
        ("packages/web/components/button/index.ts", "export {};\n"),
        ("README.md", "# Inventory\n"),
    ] {
        let path = root.join(path);
        if let Some(folder) = path.parent() {
            fs.create_dir(folder).await.expect("the folder is created");
        }
        fs.insert_file(path, text.as_bytes().to_vec()).await;
    }
    fs.set_head_and_index_for_repo(
        &root.join(".git"),
        &[
            ("src/inventory.rs", COMMITTED.to_string()),
            (
                "packages/web/components/button/index.ts",
                "export {};\n".to_string(),
            ),
            ("README.md", "# Inventory\n".to_string()),
            ("src/old_report.rs", CREATED.to_string()),
        ],
    );
    project.cx.run_until_parked();
    settle(project);
}

fn click_selector(agents: &mut VisualTestContext, selector: &'static str) {
    let bounds = agents_bounds(agents, selector);
    agents.simulate_click(bounds.center(), Modifiers::none());
    settle_window(agents);
}

#[test]
#[ignore = "writes target/design-tests/agents-window-*.png for a person to look at"]
fn conversation_and_start_page() {
    run_pixel_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        set_picture(&mut project, &fs, Some(BLUE_PICTURE)).await;
        let mut agents = open_agents_window(&mut project);
        for (theme_name, theme_key) in [("Eva Dark", "dark"), ("One Light", "light")] {
            set_theme(&mut project, theme_name);
            settle_window(&mut agents);
            save(
                &capture_window(&mut agents),
                &format!("agents-window-{theme_key}"),
            );
        }
        set_theme(&mut project, "Eva Dark");

        let conversation = agents_bounds(&mut agents, "thread-timeline");
        agents.simulate_event(ScrollWheelEvent {
            position: conversation.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(10_000.))),
            ..ScrollWheelEvent::default()
        });
        settle_window(&mut agents);
        let edit = agents_bounds(&mut agents, "thread-tool-header-3");
        agents.simulate_click(
            edit.origin + point(edit.size.width - px(40.), edit.size.height / 2.),
            Modifiers::none(),
        );
        settle_window(&mut agents);
        save(&capture_window(&mut agents), "agents-window-steps");

        click_selector(&mut agents, "new-agent-session");
        save(&capture_window(&mut agents), "agents-window-start-page");
    });
}

#[test]
#[ignore = "writes target/design-tests/agents-window-panel-*.png for a person to look at"]
fn changes_and_files() {
    run_pixel_test(async |cx| {
        let (mut project, fs) = open_design_project(cx).await;
        apply(&mut project, DEFAULT_CONFIGURATION);
        set_picture(&mut project, &fs, Some(BLUE_PICTURE)).await;
        add_code_changes(&mut project, &fs).await;
        set_theme(&mut project, "Eva Dark");
        let code_window = project.cx.update(|window, _| window.window_handle());
        let agents_window = TestAppContext::update(&mut project.cx, |cx| {
            agents_window::test_support::open_with_conversation_in(
                Path::new(PROJECT_ROOT).to_path_buf(),
                code_window,
                cx,
            )
        })
        .expect("the agents window opens");
        let mut agents = VisualTestContext::from_window(agents_window, &project.cx);
        for (width, name) in [(1180., "default"), (1700., "wide")] {
            agents.simulate_resize(gpui::size(px(width), px(900.)));
            settle_window(&mut agents);
            click_selector(&mut agents, "toggle-review");
            save(
                &capture_window(&mut agents),
                &format!("agents-window-panel-{name}-changes"),
            );
            if agents.debug_bounds("inspector-tree").is_none() {
                click_selector(&mut agents, "browse-session-files");
            }
            save(
                &capture_window(&mut agents),
                &format!("agents-window-panel-{name}-files"),
            );
            if agents.debug_bounds("inspector-tree-inventory.rs").is_none() {
                click_selector(&mut agents, "inspector-tree-src");
            }
            click_selector(&mut agents, "inspector-tree-inventory.rs");
            save(
                &capture_window(&mut agents),
                &format!("agents-window-panel-{name}-file"),
            );
            click_selector(&mut agents, "inspector-expand");
            save(
                &capture_window(&mut agents),
                &format!("agents-window-panel-{name}-expanded"),
            );
            click_selector(&mut agents, "inspector-expand");
            set_theme(&mut project, "One Light");
            settle_window(&mut agents);
            save(
                &capture_window(&mut agents),
                &format!("agents-window-panel-{name}-light"),
            );
            set_theme(&mut project, "Eva Dark");
            click_selector(&mut agents, "toggle-review");
        }
    });
}
