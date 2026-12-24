use std::time::Duration;

use gpui::{Animation, AnimationExt, Entity, EntityId, Hsla, Subscription, WeakEntity};
use ui::{LoadingGate, StyledSurface as _, SurfaceMotion, SurfacePresence, Tooltip, prelude::*};

use crate::Workspace;

const PROGRESS_BAR_WIDTH: Pixels = px(104.);
const PROGRESS_BAR_HEIGHT: Pixels = px(4.);
const INDETERMINATE_SEGMENT_FRACTION: f32 = 0.3;
const INDETERMINATE_CYCLE: Duration = Duration::from_millis(1200);
const PILL_VERTICAL_PADDING: Pixels = px(6.);
const PILL_HORIZONTAL_PADDING: Pixels = px(10.);
const PILL_CONTENT_GAP: Pixels = px(10.);

#[derive(Clone)]
pub struct BackgroundTaskProgress {
    title: SharedString,
    fraction: Option<f32>,
    details: Option<SharedString>,
}

impl BackgroundTaskProgress {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            fraction: None,
            details: None,
        }
    }

    pub fn title(&self) -> &SharedString {
        &self.title
    }

    pub fn fraction(&self) -> Option<f32> {
        self.fraction
    }

    pub fn details(&self) -> Option<&SharedString> {
        self.details.as_ref()
    }

    pub fn set_progress(
        &mut self,
        fraction: f32,
        details: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.fraction = Some(clamp_fraction(fraction));
        self.details = Some(details.into());
        cx.notify();
    }
}

fn clamp_fraction(fraction: f32) -> f32 {
    if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    }
}

#[derive(Default)]
pub(crate) struct BackgroundTasks {
    entries: Vec<BackgroundTaskEntry>,
}

impl BackgroundTasks {
    pub(crate) fn forget_unmounted(&mut self) {
        self.entries
            .retain(|entry| !entry.finished || entry.presence.is_mounted());
    }
}

struct BackgroundTaskEntry {
    task_id: EntityId,
    indicator: Entity<BackgroundTaskIndicator>,
    presence: SurfacePresence,
    finished: bool,
    _subscriptions: [Subscription; 2],
}

impl Workspace {
    /// Shows a pill for `task` until its last handle is dropped. A task that ends within
    /// [`ui::LOADING_SHOW_DELAY`] never shows one, and a pill that did show stays for
    /// [`ui::LOADING_MIN_VISIBLE`] at least.
    pub fn show_background_task(
        &mut self,
        task: &Entity<BackgroundTaskProgress>,
        cx: &mut Context<Self>,
    ) {
        let task_id = task.entity_id();
        if self
            .background_tasks
            .entries
            .iter()
            .any(|entry| entry.task_id == task_id)
        {
            return;
        }

        let indicator = cx.new(|cx| BackgroundTaskIndicator::new(task, cx));
        let subscriptions = [
            cx.observe_release(task, {
                let indicator = indicator.downgrade();
                move |_, _, cx| {
                    indicator
                        .update(cx, |indicator, cx| {
                            indicator.gate.set_loading(false, cx);
                            cx.notify();
                        })
                        .ok();
                }
            }),
            cx.observe(&indicator, |workspace, indicator, cx| {
                workspace.background_task_indicator_changed(&indicator, cx)
            }),
        ];
        self.background_tasks.entries.push(BackgroundTaskEntry {
            task_id,
            indicator,
            presence: SurfacePresence::new(),
            finished: false,
            _subscriptions: subscriptions,
        });
    }

    fn background_task_indicator_changed(
        &mut self,
        indicator: &Entity<BackgroundTaskIndicator>,
        cx: &mut Context<Self>,
    ) {
        let gate = &indicator.read(cx).gate;
        let visible = gate.indicator_visible();
        let finished = !visible && !gate.is_loading();
        let Some(entry) = self
            .background_tasks
            .entries
            .iter_mut()
            .find(|entry| &entry.indicator == indicator)
        else {
            return;
        };
        entry.finished = finished;
        if visible && !entry.presence.is_shown() {
            entry.presence.show();
            cx.notify();
        } else if !visible {
            entry.presence.hide(SurfaceMotion::BALLOON, cx);
        }
        self.background_tasks.forget_unmounted();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn background_task_titles(&self, cx: &App) -> Vec<SharedString> {
        self.background_tasks
            .entries
            .iter()
            .filter_map(|entry| entry.indicator.read(cx).task.upgrade())
            .map(|task| task.read(cx).title().clone())
            .collect()
    }

    pub(crate) fn render_background_tasks(&self, cx: &App) -> Option<Div> {
        let mut indicators = self
            .background_tasks
            .entries
            .iter()
            .filter(|entry| entry.presence.is_mounted())
            .enumerate()
            .map(|(index, entry)| {
                entry.presence.present(
                    "background-task",
                    SurfaceMotion::BALLOON,
                    true,
                    div()
                        .debug_selector(move || format!("background_task_progress_{index}"))
                        .child(entry.indicator.clone()),
                    cx,
                )
            })
            .peekable();
        indicators.peek()?;
        Some(v_flex().items_end().gap_2().children(indicators))
    }
}

struct BackgroundTaskIndicator {
    task: WeakEntity<BackgroundTaskProgress>,
    /// What the task last reported: the pill may outlast the task.
    progress: BackgroundTaskProgress,
    gate: LoadingGate,
    _task_observation: Subscription,
}

impl BackgroundTaskIndicator {
    fn new(task: &Entity<BackgroundTaskProgress>, cx: &mut Context<Self>) -> Self {
        let mut gate = LoadingGate::new();
        gate.set_loading(true, cx);
        Self {
            task: task.downgrade(),
            progress: task.read(cx).clone(),
            gate,
            _task_observation: cx.observe(task, |indicator, task, cx| {
                indicator.progress = task.read(cx).clone();
                cx.notify();
            }),
        }
    }
}

impl Render for BackgroundTaskIndicator {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = &self.progress;
        let colors = cx.theme().colors();
        let indicator_id = cx.entity_id();
        let accent = colors.text_accent;

        let progress_bar = div()
            .relative()
            .flex_none()
            .w(PROGRESS_BAR_WIDTH)
            .h(PROGRESS_BAR_HEIGHT)
            .rounded_full()
            .overflow_hidden()
            .bg(colors.border)
            .child(match progress.fraction() {
                Some(fraction) => determinate_fill(fraction, accent).into_any_element(),
                None => indeterminate_segment(indicator_id, accent).into_any_element(),
            });

        h_flex()
            .id(("background_task_progress", indicator_id))
            .occlude()
            .gap(PILL_CONTENT_GAP)
            .py(PILL_VERTICAL_PADDING)
            .px(PILL_HORIZONTAL_PADDING)
            .popup_surface(cx)
            .child(Label::new(progress.title().clone()).size(LabelSize::Small))
            .child(progress_bar)
            .when_some(progress.details().cloned(), |this, details| {
                this.tooltip(Tooltip::text(details))
            })
    }
}

fn determinate_fill(fraction: f32, accent: Hsla) -> Div {
    div()
        .debug_selector(|| "background_task_progress_fill".into())
        .h_full()
        .w(relative(fraction))
        .rounded_full()
        .bg(accent)
}

fn indeterminate_segment(indicator_id: EntityId, accent: Hsla) -> impl IntoElement {
    div()
        .debug_selector(|| "background_task_progress_indeterminate".into())
        .absolute()
        .top_0()
        .h_full()
        .w(relative(INDETERMINATE_SEGMENT_FRACTION))
        .rounded_full()
        .bg(accent)
        .with_animation(
            ("background_task_progress_indeterminate", indicator_id),
            Animation::new(INDETERMINATE_CYCLE)
                .repeat_synced()
                .with_max_fps(ui::SPINNER_MAX_FPS),
            |segment, delta| segment.left(relative(indeterminate_segment_offset(delta))),
        )
}

fn indeterminate_segment_offset(delta: f32) -> f32 {
    delta * (1.0 + INDETERMINATE_SEGMENT_FRACTION) - INDETERMINATE_SEGMENT_FRACTION
}

#[cfg(test)]
mod tests {
    use fs::FakeFs;
    use gpui::{TestAppContext, VisualTestContext};
    use project::Project;

    use ui::{LOADING_MIN_VISIBLE, LOADING_SHOW_DELAY};

    use super::*;
    use crate::tests::init_test;

    async fn workspace_window(
        cx: &mut TestAppContext,
    ) -> (Entity<Workspace>, &mut VisualTestContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        let project = Project::test(fs, [], cx).await;
        cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx))
    }

    fn tracked_task_ids(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> Vec<EntityId> {
        workspace.read_with(cx, |workspace, _| {
            workspace
                .background_tasks
                .entries
                .iter()
                .map(|entry| entry.task_id)
                .collect()
        })
    }

    fn wait(duration: Duration, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(duration);
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn a_task_that_ends_at_once_never_shows_a_pill(cx: &mut TestAppContext) {
        let (workspace, cx) = workspace_window(cx).await;
        let task = cx.new(|_| BackgroundTaskProgress::new("Checking out main…"));
        workspace.update(cx, |workspace, cx| {
            workspace.show_background_task(&task, cx)
        });
        wait(LOADING_SHOW_DELAY / 2, cx);
        assert_eq!(cx.debug_bounds("background_task_progress_0"), None);
        workspace.read_with(cx, |workspace, cx| {
            assert_eq!(
                workspace.background_task_titles(cx),
                ["Checking out main…"],
                "the workspace knows the task before it shows it"
            );
        });

        cx.update(|_, _| drop(task));
        wait(LOADING_SHOW_DELAY + LOADING_MIN_VISIBLE, cx);
        assert_eq!(cx.debug_bounds("background_task_progress_0"), None);
        assert!(tracked_task_ids(&workspace, cx).is_empty());
    }

    #[gpui::test]
    async fn a_pill_that_just_appeared_does_not_blink_away_with_its_task(cx: &mut TestAppContext) {
        let (workspace, cx) = workspace_window(cx).await;
        let task = cx.new(|_| BackgroundTaskProgress::new("Checking out main…"));
        workspace.update(cx, |workspace, cx| {
            workspace.show_background_task(&task, cx)
        });
        wait(LOADING_SHOW_DELAY, cx);
        let pill = cx.debug_bounds("background_task_progress_0");
        assert!(pill.is_some());

        cx.update(|_, _| drop(task));
        wait(LOADING_MIN_VISIBLE / 2, cx);
        assert_eq!(
            cx.debug_bounds("background_task_progress_0"),
            pill,
            "the pill keeps its text and its size"
        );
        wait(LOADING_MIN_VISIBLE / 2, cx);
        assert_eq!(cx.debug_bounds("background_task_progress_0"), None);
    }

    #[gpui::test]
    async fn the_pill_of_a_finished_task_fades_out(cx: &mut TestAppContext) {
        let (workspace, cx) = workspace_window(cx).await;
        cx.update(|_, cx| ui::enable_surface_motion(true, cx));
        let task = cx.new(|_| BackgroundTaskProgress::new("Checking out main…"));
        workspace.update(cx, |workspace, cx| {
            workspace.show_background_task(&task, cx)
        });
        wait(LOADING_SHOW_DELAY, cx);
        wait(LOADING_MIN_VISIBLE, cx);
        assert!(cx.debug_bounds("background_task_progress_0").is_some());

        cx.update(|_, _| drop(task));
        cx.run_until_parked();
        assert_eq!(
            workspace.read_with(cx, |workspace, cx| workspace.background_task_titles(cx)),
            Vec::<String>::new(),
            "the task is over at once"
        );
        assert!(
            cx.debug_bounds("background_task_progress_0").is_some(),
            "its pill is drawn while it fades out"
        );
        wait(Duration::from_millis(400), cx);
        assert_eq!(cx.debug_bounds("background_task_progress_0"), None);
        assert!(tracked_task_ids(&workspace, cx).is_empty());
    }

    #[gpui::test]
    async fn test_background_task_is_shown_until_its_last_handle_is_dropped(
        cx: &mut TestAppContext,
    ) {
        let (workspace, cx) = workspace_window(cx).await;
        assert_eq!(
            cx.debug_bounds("background_task_progress_0"),
            None,
            "no indicator is rendered before a task is shown"
        );

        let task = cx.new(|_| BackgroundTaskProgress::new("Pushing…"));
        workspace.update(cx, |workspace, cx| {
            workspace.show_background_task(&task, cx)
        });
        wait(LOADING_SHOW_DELAY, cx);

        assert_eq!(tracked_task_ids(&workspace, cx), vec![task.entity_id()]);
        assert!(
            cx.debug_bounds("background_task_progress_0").is_some(),
            "a shown task renders its indicator"
        );

        let second_handle = task.clone();
        cx.update(|_, _| drop(task));
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("background_task_progress_0").is_some(),
            "the indicator stays while any strong handle is alive"
        );

        cx.update(|_, _| drop(second_handle));
        wait(LOADING_MIN_VISIBLE, cx);
        assert!(
            tracked_task_ids(&workspace, cx).is_empty(),
            "dropping the last handle forgets the task"
        );
        assert_eq!(
            cx.debug_bounds("background_task_progress_0"),
            None,
            "the workspace re-renders without the indicator once the task is released"
        );
    }

    #[gpui::test]
    fn test_background_task_set_progress_clamps_fraction_and_stores_details(
        cx: &mut TestAppContext,
    ) {
        let task = cx.new(|_| BackgroundTaskProgress::new("Pushing…"));
        task.read_with(cx, |task, _| {
            assert_eq!(task.title().as_str(), "Pushing…");
            assert_eq!(task.fraction(), None, "a new task is indeterminate");
            assert_eq!(task.details(), None);
        });

        task.update(cx, |task, cx| {
            task.set_progress(1.7, "Writing objects: 100% (3/3)", cx)
        });
        task.read_with(cx, |task, _| {
            assert_eq!(task.fraction(), Some(1.0));
            assert_eq!(
                task.details().map(SharedString::as_str),
                Some("Writing objects: 100% (3/3)")
            );
        });

        task.update(cx, |task, cx| {
            task.set_progress(-0.5, "Counting objects: 1", cx)
        });
        task.read_with(cx, |task, _| assert_eq!(task.fraction(), Some(0.0)));

        task.update(cx, |task, cx| {
            task.set_progress(f32::NAN, "Resolving deltas", cx)
        });
        task.read_with(cx, |task, _| assert_eq!(task.fraction(), Some(0.0)));

        task.update(cx, |task, cx| {
            task.set_progress(0.4, "Writing objects:  33% (1/3)", cx)
        });
        task.read_with(cx, |task, _| {
            assert_eq!(task.fraction(), Some(0.4));
            assert_eq!(
                task.details().map(SharedString::as_str),
                Some("Writing objects:  33% (1/3)")
            );
        });
    }

    #[gpui::test]
    async fn test_background_task_becomes_determinate_after_progress(cx: &mut TestAppContext) {
        let (workspace, cx) = workspace_window(cx).await;
        let task = cx.new(|_| BackgroundTaskProgress::new("Pushing…"));
        workspace.update(cx, |workspace, cx| {
            workspace.show_background_task(&task, cx)
        });
        wait(LOADING_SHOW_DELAY, cx);

        assert!(
            cx.debug_bounds("background_task_progress_indeterminate")
                .is_some(),
            "the bar is indeterminate before the first progress update"
        );
        assert_eq!(cx.debug_bounds("background_task_progress_fill"), None);

        task.update(cx, |task, cx| {
            task.set_progress(0.4, "Writing objects:  33% (1/3)", cx)
        });
        cx.run_until_parked();

        assert_eq!(
            cx.debug_bounds("background_task_progress_indeterminate"),
            None,
            "a progress update replaces the indeterminate segment"
        );
        let fill = cx
            .debug_bounds("background_task_progress_fill")
            .expect("a determinate bar renders its fill");
        assert!(
            (fill.size.width - PROGRESS_BAR_WIDTH * 0.4).abs() < px(0.5),
            "the fill covers the reported fraction of the bar, got {:?}",
            fill.size.width
        );
    }

    #[gpui::test]
    async fn test_background_tasks_run_concurrently_and_dropping_one_keeps_the_other(
        cx: &mut TestAppContext,
    ) {
        let (workspace, cx) = workspace_window(cx).await;
        let pushing = cx.new(|_| BackgroundTaskProgress::new("Pushing…"));
        let fetching = cx.new(|_| BackgroundTaskProgress::new("Fetching…"));
        workspace.update(cx, |workspace, cx| {
            workspace.show_background_task(&pushing, cx);
            workspace.show_background_task(&fetching, cx);
            workspace.show_background_task(&pushing, cx);
        });
        wait(LOADING_SHOW_DELAY, cx);

        assert_eq!(
            tracked_task_ids(&workspace, cx),
            vec![pushing.entity_id(), fetching.entity_id()],
            "each task is tracked once even when shown twice"
        );
        assert!(cx.debug_bounds("background_task_progress_0").is_some());
        assert!(cx.debug_bounds("background_task_progress_1").is_some());

        cx.update(|_, _| drop(pushing));
        wait(LOADING_MIN_VISIBLE, cx);

        assert_eq!(
            tracked_task_ids(&workspace, cx),
            vec![fetching.entity_id()],
            "releasing one task keeps the other"
        );
        assert!(cx.debug_bounds("background_task_progress_0").is_some());
        assert_eq!(cx.debug_bounds("background_task_progress_1"), None);
    }
}
