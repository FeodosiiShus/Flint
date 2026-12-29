use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Pixels, Render, Role, Styled,
    TestAppContext, VisualTestContext, Window, div, px,
};
use settings::SettingsStore;
use ui::{ContextMenu, ContextMenuEntry, prelude::*};

const DEFAULT_REM_SIZE: Pixels = px(15.);
const MENU_WIDTH: Pixels = px(240.);
const MENU_GAP: Pixels = px(32.);

type Choice = (&'static str, &'static str);

struct Probe<F>(F);

impl<F: Fn(&mut Window, &mut App) -> AnyElement + 'static> Render for Probe<F> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(DEFAULT_REM_SIZE);
        div().flex().items_start().p_4().child((self.0)(window, cx))
    }
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

fn open(
    cx: &mut TestAppContext,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Probe(build));
    cx.run_until_parked();
    cx
}

fn option_entry(
    name: &'static str,
    detail: Option<&'static str>,
    checked: bool,
) -> ContextMenuEntry {
    let entry = ContextMenuEntry::new(name)
        .toggleable(IconPosition::Start, checked)
        .handler(|_, _| {});
    match detail {
        Some(detail) => entry.detail(detail),
        None => entry,
    }
}

fn open_pair<'a>(
    cx: &'a mut TestAppContext,
    choices: &'static [Choice],
) -> &'a mut VisualTestContext {
    open(cx, move |window, cx| {
        let reference: Entity<ContextMenu> =
            window.use_keyed_state("reference-menu", cx, |window, cx| {
                ContextMenu::new(window, cx, |menu, _, _| {
                    let mut menu = menu.fixed_width(MENU_WIDTH.into());
                    for (index, (name, _)) in choices.iter().enumerate() {
                        menu = menu.item(option_entry(*name, None, index == 0));
                    }
                    menu
                })
            });
        let described: Entity<ContextMenu> =
            window.use_keyed_state("described-menu", cx, |window, cx| {
                ContextMenu::new(window, cx, |menu, _, _| {
                    let mut menu = menu.fixed_width(MENU_WIDTH.into());
                    for (index, (name, detail)) in choices.iter().enumerate() {
                        menu = menu.item(option_entry(*name, Some(*detail), index == 0));
                    }
                    menu
                })
            });
        div()
            .flex()
            .items_start()
            .gap(MENU_GAP)
            .child(reference)
            .child(described)
            .into_any_element()
    })
}

fn label_boxes(cx: &mut VisualTestContext) -> Vec<(String, f64, f64)> {
    let scale = f64::from(cx.update(|window, _| window.scale_factor()));
    let mut labels = cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter(|node| node.role() == Role::Label)
            .filter_map(|node| {
                let value = node.value()?.to_string();
                let bounds = node.bounds()?;
                Some((value, bounds.x0, (bounds.x1 - bounds.x0) / scale))
            })
            .collect::<Vec<_>>()
    });
    labels.sort_by(|left, right| left.1.total_cmp(&right.1));
    labels
}

#[track_caller]
fn assert_name_is_whole(labels: &[(String, f64, f64)], name: &str) {
    let found: Vec<(f64, f64)> = labels
        .iter()
        .filter_map(|entry| {
            let (text, x, width) = entry;
            (text.as_str() == name).then_some((*x, *width))
        })
        .collect();
    assert_eq!(
        found.len(),
        2,
        "`{name}` should be drawn once in each menu: {found:?}"
    );
    let reference = found[0].1;
    let described = found[1].1;
    assert!(
        reference > 10.,
        "`{name}` should have a measurable width: {reference}"
    );
    assert!(
        (described - reference).abs() <= 1.5,
        "`{name}` is cut off beside its description: {described} px wide instead of {reference} px"
    );
}

static MODE_CHOICES: [Choice; 4] = [
    (
        "Plan",
        "Plan-only mode that helps break ideas down into an implementation plan without making any changes until the plan is approved",
    ),
    (
        "Quick Spec",
        "Fast spec workflow: clarify, then auto-generate requirements, design, and tasks from the conversation",
    ),
    (
        "semantic_reviewer",
        "Behavioral, narrative code review of a local or PR diff. Writes a review document and a verdict from the changes",
    ),
    (
        "Workspace access",
        "Read and write files inside the current workspace, including files outside the checked-in project folders",
    ),
];

#[gpui::test]
fn long_descriptions_do_not_cut_mode_names(cx: &mut TestAppContext) {
    let cx = open_pair(cx, &MODE_CHOICES);
    let labels = label_boxes(cx);
    for (name, _) in &MODE_CHOICES {
        assert_name_is_whole(&labels, *name);
    }
}

static WORKTREE_CHOICES: [Choice; 3] = [
    (
        "feature_wt-one",
        "/Users/alex/WebstormProjects/Flint-worktrees/feature_wt-one/crates/agents_window/src/thread_view",
    ),
    (
        "feature_wt-two",
        "/Users/alex/WebstormProjects/Flint-worktrees/feature_wt-two/crates/agents_window/src/thread_view",
    ),
    (
        "feature_wt-three",
        "/Users/alex/WebstormProjects/Flint-worktrees/feature_wt-three/crates/ui/src/components",
    ),
];

#[gpui::test]
fn long_paths_do_not_cut_worktree_names_with_the_same_beginning(cx: &mut TestAppContext) {
    let cx = open_pair(cx, &WORKTREE_CHOICES);
    let labels = label_boxes(cx);
    for (name, _) in &WORKTREE_CHOICES {
        assert_name_is_whole(&labels, *name);
    }
}
