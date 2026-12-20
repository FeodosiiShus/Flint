use super::*;

fn assert_px_close(actual: Pixels, expected: Pixels) {
    let delta = if actual > expected {
        actual - expected
    } else {
        expected - actual
    };
    assert!(
        delta <= px(0.01),
        "actual {actual:?} expected {expected:?} delta {delta:?}"
    );
}

#[test]
fn project_tab_metrics_scaled_0() {
    let scale: f32 = 0.01000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_1() {
    let scale: f32 = 0.02000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_2() {
    let scale: f32 = 0.03000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_3() {
    let scale: f32 = 0.04000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_4() {
    let scale: f32 = 0.05000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_5() {
    let scale: f32 = 0.06000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_6() {
    let scale: f32 = 0.07000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_7() {
    let scale: f32 = 0.08000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_8() {
    let scale: f32 = 0.09000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_9() {
    let scale: f32 = 0.10000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_10() {
    let scale: f32 = 0.11000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_11() {
    let scale: f32 = 0.12000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_12() {
    let scale: f32 = 0.13000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_13() {
    let scale: f32 = 0.14000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_14() {
    let scale: f32 = 0.15000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_15() {
    let scale: f32 = 0.16000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_16() {
    let scale: f32 = 0.17000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_17() {
    let scale: f32 = 0.18000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_18() {
    let scale: f32 = 0.19000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_19() {
    let scale: f32 = 0.20000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_20() {
    let scale: f32 = 0.21000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_21() {
    let scale: f32 = 0.22000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_22() {
    let scale: f32 = 0.23000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_23() {
    let scale: f32 = 0.24000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_24() {
    let scale: f32 = 0.25000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_25() {
    let scale: f32 = 0.26000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_26() {
    let scale: f32 = 0.27000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_27() {
    let scale: f32 = 0.28000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_28() {
    let scale: f32 = 0.29000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_29() {
    let scale: f32 = 0.30000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_30() {
    let scale: f32 = 0.31000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_31() {
    let scale: f32 = 0.32000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_32() {
    let scale: f32 = 0.33000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_33() {
    let scale: f32 = 0.34000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_34() {
    let scale: f32 = 0.35000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_35() {
    let scale: f32 = 0.36000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_36() {
    let scale: f32 = 0.37000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_37() {
    let scale: f32 = 0.38000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_38() {
    let scale: f32 = 0.39000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_39() {
    let scale: f32 = 0.40000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_40() {
    let scale: f32 = 0.41000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_41() {
    let scale: f32 = 0.42000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_42() {
    let scale: f32 = 0.43000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_43() {
    let scale: f32 = 0.44000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_44() {
    let scale: f32 = 0.45000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_45() {
    let scale: f32 = 0.46000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_46() {
    let scale: f32 = 0.47000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_47() {
    let scale: f32 = 0.48000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_48() {
    let scale: f32 = 0.49000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_49() {
    let scale: f32 = 0.50000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_50() {
    let scale: f32 = 0.51000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_51() {
    let scale: f32 = 0.52000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_52() {
    let scale: f32 = 0.53000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_53() {
    let scale: f32 = 0.54000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_54() {
    let scale: f32 = 0.55000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_55() {
    let scale: f32 = 0.56000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_56() {
    let scale: f32 = 0.57000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_57() {
    let scale: f32 = 0.58000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_58() {
    let scale: f32 = 0.59000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_59() {
    let scale: f32 = 0.60000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_60() {
    let scale: f32 = 0.61000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_61() {
    let scale: f32 = 0.62000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_62() {
    let scale: f32 = 0.63000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_63() {
    let scale: f32 = 0.64000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_64() {
    let scale: f32 = 0.65000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_65() {
    let scale: f32 = 0.66000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_66() {
    let scale: f32 = 0.67000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_67() {
    let scale: f32 = 0.68000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_68() {
    let scale: f32 = 0.69000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_69() {
    let scale: f32 = 0.70000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_70() {
    let scale: f32 = 0.71000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_71() {
    let scale: f32 = 0.72000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_72() {
    let scale: f32 = 0.73000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_73() {
    let scale: f32 = 0.74000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_74() {
    let scale: f32 = 0.75000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_75() {
    let scale: f32 = 0.76000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_76() {
    let scale: f32 = 0.77000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_77() {
    let scale: f32 = 0.78000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_78() {
    let scale: f32 = 0.79000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_79() {
    let scale: f32 = 0.80000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_80() {
    let scale: f32 = 0.81000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_81() {
    let scale: f32 = 0.82000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_82() {
    let scale: f32 = 0.83000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_83() {
    let scale: f32 = 0.84000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_84() {
    let scale: f32 = 0.85000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_85() {
    let scale: f32 = 0.86000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_86() {
    let scale: f32 = 0.87000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_87() {
    let scale: f32 = 0.88000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_88() {
    let scale: f32 = 0.89000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_89() {
    let scale: f32 = 0.90000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_90() {
    let scale: f32 = 0.91000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_91() {
    let scale: f32 = 0.92000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_92() {
    let scale: f32 = 0.93000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_93() {
    let scale: f32 = 0.94000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_94() {
    let scale: f32 = 0.95000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_95() {
    let scale: f32 = 0.96000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_96() {
    let scale: f32 = 0.97000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_97() {
    let scale: f32 = 0.98000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_98() {
    let scale: f32 = 0.99000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_99() {
    let scale: f32 = 1.00000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_100() {
    let scale: f32 = 1.01000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_101() {
    let scale: f32 = 1.02000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_102() {
    let scale: f32 = 1.03000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_103() {
    let scale: f32 = 1.04000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_104() {
    let scale: f32 = 1.05000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_105() {
    let scale: f32 = 1.06000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_106() {
    let scale: f32 = 1.07000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_107() {
    let scale: f32 = 1.08000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_108() {
    let scale: f32 = 1.09000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_109() {
    let scale: f32 = 1.10000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_110() {
    let scale: f32 = 1.11000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_111() {
    let scale: f32 = 1.12000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_112() {
    let scale: f32 = 1.13000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_113() {
    let scale: f32 = 1.14000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_114() {
    let scale: f32 = 1.15000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_115() {
    let scale: f32 = 1.16000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_116() {
    let scale: f32 = 1.17000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_117() {
    let scale: f32 = 1.18000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_118() {
    let scale: f32 = 1.19000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_119() {
    let scale: f32 = 1.20000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_120() {
    let scale: f32 = 1.21000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_121() {
    let scale: f32 = 1.22000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_122() {
    let scale: f32 = 1.23000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_123() {
    let scale: f32 = 1.24000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_124() {
    let scale: f32 = 1.25000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_125() {
    let scale: f32 = 1.26000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_126() {
    let scale: f32 = 1.27000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_127() {
    let scale: f32 = 1.28000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_128() {
    let scale: f32 = 1.29000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_129() {
    let scale: f32 = 1.30000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_130() {
    let scale: f32 = 1.31000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_131() {
    let scale: f32 = 1.32000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_132() {
    let scale: f32 = 1.33000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_133() {
    let scale: f32 = 1.34000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_134() {
    let scale: f32 = 1.35000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_135() {
    let scale: f32 = 1.36000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_136() {
    let scale: f32 = 1.37000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_137() {
    let scale: f32 = 1.38000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_138() {
    let scale: f32 = 1.39000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_139() {
    let scale: f32 = 1.40000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_140() {
    let scale: f32 = 1.41000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_141() {
    let scale: f32 = 1.42000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_142() {
    let scale: f32 = 1.43000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_143() {
    let scale: f32 = 1.44000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_144() {
    let scale: f32 = 1.45000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_145() {
    let scale: f32 = 1.46000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_146() {
    let scale: f32 = 1.47000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_147() {
    let scale: f32 = 1.48000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_148() {
    let scale: f32 = 1.49000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_149() {
    let scale: f32 = 1.50000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_150() {
    let scale: f32 = 1.51000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_151() {
    let scale: f32 = 1.52000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_152() {
    let scale: f32 = 1.53000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_153() {
    let scale: f32 = 1.54000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_154() {
    let scale: f32 = 1.55000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_155() {
    let scale: f32 = 1.56000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_156() {
    let scale: f32 = 1.57000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_157() {
    let scale: f32 = 1.58000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_158() {
    let scale: f32 = 1.59000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_159() {
    let scale: f32 = 1.60000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_160() {
    let scale: f32 = 1.61000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_161() {
    let scale: f32 = 1.62000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_162() {
    let scale: f32 = 1.63000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_163() {
    let scale: f32 = 1.64000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_164() {
    let scale: f32 = 1.65000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_165() {
    let scale: f32 = 1.66000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_166() {
    let scale: f32 = 1.67000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_167() {
    let scale: f32 = 1.68000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_168() {
    let scale: f32 = 1.69000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_169() {
    let scale: f32 = 1.70000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_170() {
    let scale: f32 = 1.71000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_171() {
    let scale: f32 = 1.72000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_172() {
    let scale: f32 = 1.73000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_173() {
    let scale: f32 = 1.74000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_174() {
    let scale: f32 = 1.75000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_175() {
    let scale: f32 = 1.76000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_176() {
    let scale: f32 = 1.77000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_177() {
    let scale: f32 = 1.78000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_178() {
    let scale: f32 = 1.79000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_179() {
    let scale: f32 = 1.80000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_180() {
    let scale: f32 = 1.81000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_181() {
    let scale: f32 = 1.82000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_182() {
    let scale: f32 = 1.83000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_183() {
    let scale: f32 = 1.84000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_184() {
    let scale: f32 = 1.85000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_185() {
    let scale: f32 = 1.86000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_186() {
    let scale: f32 = 1.87000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_187() {
    let scale: f32 = 1.88000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_188() {
    let scale: f32 = 1.89000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_189() {
    let scale: f32 = 1.90000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_190() {
    let scale: f32 = 1.91000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_191() {
    let scale: f32 = 1.92000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_192() {
    let scale: f32 = 1.93000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_193() {
    let scale: f32 = 1.94000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_194() {
    let scale: f32 = 1.95000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_195() {
    let scale: f32 = 1.96000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_196() {
    let scale: f32 = 1.97000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_197() {
    let scale: f32 = 1.98000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_198() {
    let scale: f32 = 1.99000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_199() {
    let scale: f32 = 2.00000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_200() {
    let scale: f32 = 0.07142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_201() {
    let scale: f32 = 0.14285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_202() {
    let scale: f32 = 0.21428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_203() {
    let scale: f32 = 0.28571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_204() {
    let scale: f32 = 0.35714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_205() {
    let scale: f32 = 0.42857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_206() {
    let scale: f32 = 0.57142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_207() {
    let scale: f32 = 0.64285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_208() {
    let scale: f32 = 0.71428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_209() {
    let scale: f32 = 0.78571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_210() {
    let scale: f32 = 0.85714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_211() {
    let scale: f32 = 0.92857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_212() {
    let scale: f32 = 1.07142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_213() {
    let scale: f32 = 1.14285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_214() {
    let scale: f32 = 1.21428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_215() {
    let scale: f32 = 1.28571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_216() {
    let scale: f32 = 1.35714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_217() {
    let scale: f32 = 1.42857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_218() {
    let scale: f32 = 1.57142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_219() {
    let scale: f32 = 1.64285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_220() {
    let scale: f32 = 1.71428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_221() {
    let scale: f32 = 1.78571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_222() {
    let scale: f32 = 1.85714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_223() {
    let scale: f32 = 1.92857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_224() {
    let scale: f32 = 2.07142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_225() {
    let scale: f32 = 2.14285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_226() {
    let scale: f32 = 2.21428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_227() {
    let scale: f32 = 2.28571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_228() {
    let scale: f32 = 2.35714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_229() {
    let scale: f32 = 2.42857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_230() {
    let scale: f32 = 2.50000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_231() {
    let scale: f32 = 2.57142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_232() {
    let scale: f32 = 2.64285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_233() {
    let scale: f32 = 2.71428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_234() {
    let scale: f32 = 2.78571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_235() {
    let scale: f32 = 2.85714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_236() {
    let scale: f32 = 2.92857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_237() {
    let scale: f32 = 3.00000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_238() {
    let scale: f32 = 3.07142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_239() {
    let scale: f32 = 3.14285714;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_240() {
    let scale: f32 = 3.21428571;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_241() {
    let scale: f32 = 3.28571429;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_242() {
    let scale: f32 = 3.35714286;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_243() {
    let scale: f32 = 3.42857143;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_244() {
    let scale: f32 = 3.50000000;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}

#[test]
fn project_tab_metrics_scaled_245() {
    let scale: f32 = 3.57142857;
    let metrics = ProjectTabMetrics::scaled(scale);
    assert_px_close(metrics.close_slot, PROJECT_TAB_CLOSE_SLOT * scale);
    assert_px_close(metrics.tab_padding_x, PROJECT_TAB_PADDING_X * scale);
    assert_px_close(metrics.tab_close_gap, PROJECT_TAB_CLOSE_GAP * scale);
    assert_px_close(metrics.tab_min_width, PROJECT_TAB_MIN_WIDTH * scale);
    assert_px_close(metrics.tab_max_width, PROJECT_TAB_MAX_WIDTH * scale);
    assert_px_close(metrics.tab_fill_inset, PROJECT_TAB_FILL_INSET * scale);
    assert_px_close(metrics.tabs_gap, PROJECT_TABS_GAP * scale);
    let chrome = metrics.tab_padding_x * 2. + metrics.close_slot + metrics.tab_close_gap;
    let baseline = ProjectTabMetrics::scaled(1.0);
    let baseline_chrome =
        baseline.tab_padding_x * 2. + baseline.close_slot + baseline.tab_close_gap;
    assert_px_close(chrome, baseline_chrome * scale);
    assert!(metrics.tab_min_width <= metrics.tab_max_width);
    assert!(metrics.tab_min_width >= chrome);
}
