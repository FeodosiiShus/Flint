#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1447 lines")
)]
use crate::branch_refs::is_branch_of_known_remote;
use git::repository::split_remote_branch;
use std::{cmp::Ordering, ops::Range};

use collections::HashMap;
use gpui::{
    AnyView, Bounds, Corners, Font, Hsla, ShapedLine, TextAlign, TextRun, TransformationMatrix,
    fill, point, size,
};
use ui::{GLASS_RADIUS_XSMALL, TextSize, prelude::*, strong_text, tooltip_container, window_fills};
use util::ResultExt;

use crate::git_log::{graph::natural_compare, properties::HEAD_REVISION};

const TAG_DECORATION_PREFIX: &str = "tag: ";
const SYMBOLIC_REF_SEPARATOR: &str = " -> ";
const OTHER_REF_PREFIX: &str = "refs/";
const ORIGIN_HEAD: &str = "origin/HEAD";
const MASTER: &str = "master";
const MAIN: &str = "main";
const ORIGIN_MASTER: &str = "origin/master";
const ORIGIN_MAIN: &str = "origin/main";
const REMOTE_TABLE_SEPARATOR: &str = " & ";
const SEPARATOR: char = '/';
const DETACHED_HEAD_GROUP_NAME: &str = "Detached HEAD";

pub(crate) const DETACHED_HEAD_TOOLTIP: &str = "New commits may be lost because the current commit is not on any branch.\nCheck out a branch to avoid that.";

const CHIP_HEIGHT: Pixels = px(18.);
const CHIP_HORIZONTAL_PADDING: Pixels = px(6.);
const CHIP_GAP: Pixels = px(4.);
const LABEL_ICON_SIZE: Pixels = px(12.);
const ICON_TEXT_GAP: Pixels = px(4.);
const WARNING_ICON_SIZE: Pixels = px(16.);
const MAX_LABEL_WIDTH: Pixels = px(150.);
const MAX_LENGTH: usize = 22;
const TWO_DOTS: &str = "..";
const ELLIPSIS: &str = "\u{2026}";

const REFS_LIMIT: usize = 10;
const TOOLTIP_ICON_SIZE: Pixels = px(16.);
const TOOLTIP_ICON_TEXT_GAP: Pixels = px(8.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RefLabelKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
    Other,
}

impl RefLabelKind {
    pub(crate) fn is_branch(self) -> bool {
        matches!(self, Self::Head | Self::LocalBranch | Self::RemoteBranch)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RefLabel {
    pub name: SharedString,
    pub kind: RefLabelKind,
}

pub(crate) fn parse_ref_labels(
    ref_names: &[SharedString],
    remote_names: &[SharedString],
) -> Vec<RefLabel> {
    let mut labels = Vec::new();
    for decoration in ref_names {
        if let Some(tag) = decoration.strip_prefix(TAG_DECORATION_PREFIX) {
            push_ref_label(&mut labels, tag.trim(), RefLabelKind::Tag);
        } else {
            for name in decoration.split(SYMBOLIC_REF_SEPARATOR).map(str::trim) {
                push_ref_label(&mut labels, name, ref_label_kind(name, remote_names));
            }
        }
    }
    labels
}

fn push_ref_label(labels: &mut Vec<RefLabel>, name: &str, kind: RefLabelKind) {
    if !name.is_empty() && name != ORIGIN_HEAD {
        labels.push(RefLabel {
            name: SharedString::new(name),
            kind,
        });
    }
}

fn ref_label_kind(name: &str, remote_names: &[SharedString]) -> RefLabelKind {
    if name == HEAD_REVISION {
        RefLabelKind::Head
    } else if name.starts_with(OTHER_REF_PREFIX) {
        RefLabelKind::Other
    } else if is_branch_of_known_remote(name, remote_names) {
        RefLabelKind::RemoteBranch
    } else {
        RefLabelKind::LocalBranch
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum LabelOrderType {
    Head,
    CurrentBranch,
    Master,
    OriginMaster,
    LocalBranch,
    RemoteBranch,
    Tag,
    Other,
}

fn label_order_type(label: &RefLabel, current_branch: Option<&str>) -> LabelOrderType {
    let name = label.name.as_ref();
    match label.kind {
        RefLabelKind::Head => LabelOrderType::Head,
        RefLabelKind::Tag => LabelOrderType::Tag,
        RefLabelKind::LocalBranch if current_branch == Some(name) => LabelOrderType::CurrentBranch,
        RefLabelKind::LocalBranch if name == MASTER || name == MAIN => LabelOrderType::Master,
        RefLabelKind::LocalBranch => LabelOrderType::LocalBranch,
        RefLabelKind::RemoteBranch if name == ORIGIN_MASTER || name == ORIGIN_MAIN => {
            LabelOrderType::OriginMaster
        }
        RefLabelKind::RemoteBranch => LabelOrderType::RemoteBranch,
        RefLabelKind::Other => LabelOrderType::Other,
    }
}

pub(crate) fn compare_ref_labels(
    left: &RefLabel,
    right: &RefLabel,
    current_branch: Option<&str>,
) -> Ordering {
    label_order_type(left, current_branch)
        .cmp(&label_order_type(right, current_branch))
        .then_with(|| natural_compare(&left.name, &right.name))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RefGroupingContext {
    pub current_branch: Option<SharedString>,
    pub upstreams: HashMap<SharedString, SharedString>,
    pub remote_names: Vec<SharedString>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RefLabelGroup {
    pub name: SharedString,
    pub labels: Vec<RefLabel>,
    pub is_detached_head: bool,
}

fn simple_group(name: SharedString, labels: Vec<RefLabel>) -> RefLabelGroup {
    RefLabelGroup {
        name,
        labels,
        is_detached_head: false,
    }
}

type KindGroups = Vec<(RefLabelKind, Vec<RefLabel>)>;

pub(crate) fn group_ref_labels(
    labels: &[RefLabel],
    context: &RefGroupingContext,
    show_tag_names: bool,
) -> Vec<RefLabelGroup> {
    if labels.is_empty() {
        return Vec::new();
    }
    let current_branch = context.current_branch.as_deref();
    let mut sorted_labels = labels.to_vec();
    sorted_labels.sort_by(|left, right| compare_ref_labels(left, right, current_branch));
    let mut grouped = group_by_kind(sorted_labels);
    let head_labels = take_kind(&mut grouped, RefLabelKind::Head);

    let tracked = tracked_groups(&grouped, context);
    for group in &tracked {
        if let [local, remote] = group.labels.as_slice() {
            remove_label(&mut grouped, local);
            remove_label(&mut grouped, remote);
        }
    }

    let current_branch_group = context.current_branch.as_ref().and_then(|branch_name| {
        let label = take_local_branch(&mut grouped, branch_name)?;
        Some(simple_group(branch_name.clone(), vec![label]))
    });

    let leading_groups = current_branch_group.into_iter().chain(tracked).collect();
    let mut result = build_groups(leading_groups, grouped, show_tag_names);
    if head_labels.is_empty() {
        return result;
    }
    if context.current_branch.is_none() {
        result.insert(
            0,
            RefLabelGroup {
                name: SharedString::new_static(DETACHED_HEAD_GROUP_NAME),
                labels: head_labels,
                is_detached_head: true,
            },
        );
    } else if let Some(first_group) = result.first_mut() {
        first_group.labels = head_labels
            .into_iter()
            .chain(std::mem::take(&mut first_group.labels))
            .collect();
    } else {
        result.insert(0, simple_group(SharedString::default(), head_labels));
    }
    result
}

fn group_by_kind(labels: impl IntoIterator<Item = RefLabel>) -> KindGroups {
    let mut groups: KindGroups = Vec::new();
    for label in labels {
        match groups.iter_mut().find(|(kind, _)| *kind == label.kind) {
            Some((_, members)) => members.push(label),
            None => groups.push((label.kind, vec![label])),
        }
    }
    groups
}

fn take_kind(groups: &mut KindGroups, kind: RefLabelKind) -> Vec<RefLabel> {
    match groups
        .iter()
        .position(|(group_kind, _)| *group_kind == kind)
    {
        Some(index) => groups.remove(index).1,
        None => Vec::new(),
    }
}

fn labels_of_kind(groups: &KindGroups, kind: RefLabelKind) -> &[RefLabel] {
    groups
        .iter()
        .find(|(group_kind, _)| *group_kind == kind)
        .map(|(_, labels)| labels.as_slice())
        .unwrap_or_default()
}

fn remove_label(groups: &mut KindGroups, label: &RefLabel) {
    let Some(group_index) = groups
        .iter()
        .position(|(group_kind, _)| *group_kind == label.kind)
    else {
        return;
    };
    let Some((_, members)) = groups.get_mut(group_index) else {
        return;
    };
    if let Some(member_index) = members.iter().position(|member| member == label) {
        members.remove(member_index);
    }
    if members.is_empty() {
        groups.remove(group_index);
    }
}

fn take_local_branch(groups: &mut KindGroups, name: &str) -> Option<RefLabel> {
    let (_, members) = groups
        .iter_mut()
        .find(|(kind, _)| *kind == RefLabelKind::LocalBranch)?;
    let index = members
        .iter()
        .position(|member| member.name.as_ref() == name)?;
    Some(members.remove(index))
}

fn tracked_groups(groups: &KindGroups, context: &RefGroupingContext) -> Vec<RefLabelGroup> {
    let remotes = labels_of_kind(groups, RefLabelKind::RemoteBranch);
    labels_of_kind(groups, RefLabelKind::LocalBranch)
        .iter()
        .filter_map(|local| tracked_group(local, remotes, context))
        .collect()
}

fn tracked_group(
    local: &RefLabel,
    remotes: &[RefLabel],
    context: &RefGroupingContext,
) -> Option<RefLabelGroup> {
    if let Some(upstream) = context.upstreams.get(&local.name)
        && let Some(tracked) = remotes.iter().find(|remote| remote.name == *upstream)
        && let Some((remote_name, _)) = split_remote_branch(upstream, &context.remote_names)
    {
        return Some(tracked_pair(remote_name, local, tracked));
    }
    context.remote_names.iter().find_map(|remote_name| {
        let candidate_name = format!("{remote_name}{SEPARATOR}{}", local.name);
        remotes
            .iter()
            .find(|remote| remote.name.as_ref() == candidate_name)
            .map(|remote| tracked_pair(remote_name, local, remote))
    })
}

fn tracked_pair(remote_name: &str, local: &RefLabel, remote: &RefLabel) -> RefLabelGroup {
    simple_group(
        SharedString::from(format!(
            "{remote_name}{REMOTE_TABLE_SEPARATOR}{}",
            local.name
        )),
        vec![local.clone(), remote.clone()],
    )
}

fn build_groups(
    groups: Vec<RefLabelGroup>,
    grouped: KindGroups,
    show_tag_names: bool,
) -> Vec<RefLabelGroup> {
    if grouped.iter().all(|(_, labels)| labels.is_empty()) {
        return groups;
    }
    let mut result = groups;
    for (kind, labels) in grouped {
        if kind.is_branch() {
            result.extend(
                labels
                    .into_iter()
                    .map(|label| simple_group(label.name.clone(), vec![label])),
            );
        } else {
            result.extend(labels.into_iter().map(|label| {
                let name = if show_tag_names {
                    label.name.clone()
                } else {
                    SharedString::default()
                };
                simple_group(name, vec![label])
            }));
        }
    }
    result
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RefLabelsStyle {
    pub font: Font,
    pub font_size: Pixels,
    pub compact: bool,
    pub current_branch: Option<SharedString>,
}

#[derive(Clone, Debug)]
pub(crate) struct RefLabelsLayout {
    labels: Vec<LabelPresentation>,
    width: Pixels,
    font_height: Pixels,
    ascent: Pixels,
    warning_range: Option<Range<Pixels>>,
}

impl RefLabelsLayout {
    pub(crate) fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    pub(crate) fn width(&self) -> Pixels {
        self.width
    }

    pub(crate) fn height(&self) -> Pixels {
        if self.labels.is_empty() {
            Pixels::ZERO
        } else {
            CHIP_HEIGHT
        }
    }

    pub(crate) fn warning_range(&self) -> Option<Range<Pixels>> {
        self.warning_range.clone()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabelIcon {
    Branch,
    Tag,
}

impl LabelIcon {
    fn name(self) -> IconName {
        match self {
            Self::Branch => IconName::GitBranch,
            Self::Tag => IconName::TagLabel,
        }
    }

    fn width(self) -> Pixels {
        LABEL_ICON_SIZE
    }
}

fn group_icon(group: &RefLabelGroup) -> LabelIcon {
    if group.labels.iter().any(|label| label.kind.is_branch()) {
        LabelIcon::Branch
    } else {
        LabelIcon::Tag
    }
}

fn group_text_color(
    group: &RefLabelGroup,
    foreground: Hsla,
    strong: Hsla,
    current_branch: Option<&str>,
) -> Hsla {
    let is_current = group.is_detached_head
        || current_branch.is_some_and(|branch| {
            group.labels.iter().any(|label| {
                label.kind == RefLabelKind::LocalBranch && label.name.as_ref() == branch
            })
        });
    if is_current { strong } else { foreground }
}

fn icon_size(icon: IconName) -> Pixels {
    match icon {
        IconName::Warning => WARNING_ICON_SIZE,
        _ => LABEL_ICON_SIZE,
    }
}

#[derive(Clone, Debug)]
struct LabelPresentation {
    text: Option<ShapedLine>,
    icon: Option<(IconName, Hsla)>,
    chip: bool,
    width: Pixels,
}

impl LabelPresentation {
    fn warning(icon: IconName, color: Hsla) -> Self {
        Self {
            text: None,
            icon: Some((icon, color)),
            chip: false,
            width: icon_size(icon),
        }
    }

    fn chip(icon: Option<(IconName, Hsla)>, text: Option<ShapedLine>) -> Self {
        let icon_width = icon.map_or(Pixels::ZERO, |(icon, _)| icon_size(icon));
        let text_width = text.as_ref().map_or(Pixels::ZERO, |text| text.width());
        let gap = if icon_width > Pixels::ZERO && text_width > Pixels::ZERO {
            ICON_TEXT_GAP
        } else {
            Pixels::ZERO
        };
        let width = CHIP_HORIZONTAL_PADDING * 2. + icon_width + gap + text_width;
        Self {
            text,
            icon,
            chip: true,
            width,
        }
    }
}

#[derive(Debug, PartialEq)]
struct PlannedLabel {
    text: SharedString,
    icon: Option<LabelIcon>,
    text_color: Hsla,
}

fn font_metrics(font: &Font, font_size: Pixels, window: &Window) -> (Pixels, Pixels) {
    let text_system = window.text_system();
    let font_id = text_system.resolve_font(font);
    let ascent = text_system.ascent(font_id, font_size);
    let font_height = ascent + text_system.descent(font_id, font_size).abs();
    (ascent, font_height)
}

fn chip_chrome(icon: LabelIcon) -> Pixels {
    CHIP_HORIZONTAL_PADDING * 2. + icon.width() + ICON_TEXT_GAP
}

fn text_width_in(state: &str, text: &str, measure: &dyn Fn(&str) -> Pixels) -> Pixels {
    if state.is_empty() {
        Pixels::ZERO
    } else {
        measure(text)
    }
}

fn planned_label_width(
    icon: LabelIcon,
    text: &str,
    state: &str,
    measure: &dyn Fn(&str) -> Pixels,
) -> Pixels {
    let text_width = text_width_in(state, text, measure);
    CHIP_HORIZONTAL_PADDING * 2.
        + icon.width()
        + if text_width > Pixels::ZERO {
            ICON_TEXT_GAP
        } else {
            Pixels::ZERO
        }
        + text_width
}

fn plus_label(count: usize, color: Hsla) -> PlannedLabel {
    PlannedLabel {
        text: SharedString::from(format!("+{count}")),
        icon: None,
        text_color: color,
    }
}

pub(crate) fn layout_ref_labels(
    groups: &[RefLabelGroup],
    available_width: Pixels,
    style: &RefLabelsStyle,
    foreground: Hsla,
    window: &Window,
    cx: &App,
) -> RefLabelsLayout {
    let (ascent, font_height) = font_metrics(&style.font, style.font_size, window);
    let mut layout = RefLabelsLayout {
        labels: Vec::new(),
        width: Pixels::ZERO,
        font_height,
        ascent,
        warning_range: None,
    };
    let Some(first_group) = groups.first() else {
        return layout;
    };
    let strong = strong_text(cx);
    let text_system = window.text_system();
    let shape = |text: SharedString, color: Hsla| {
        let runs = [TextRun {
            len: text.len(),
            font: style.font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        text_system.shape_line(text, style.font_size, &runs, None)
    };
    let measure = |text: &str| shape(SharedString::new(text), foreground).width();

    let detached_head = first_group
        .is_detached_head
        .then(|| LabelPresentation::warning(IconName::Warning, cx.theme().status().warning));
    let warning_width = detached_head
        .as_ref()
        .map_or(Pixels::ZERO, |label| label.width + CHIP_GAP);
    let available_for_labels = available_width - warning_width;
    let (visible_groups, hidden_count) = compact_plan(groups, style.compact);
    let planned_labels = plan_reference_labels(
        visible_groups,
        available_for_labels,
        style.compact,
        foreground,
        strong,
        style.current_branch.as_deref(),
        &measure,
    );

    let detached_head_width = detached_head.as_ref().map(|label| label.width);
    if let Some(detached_head) = detached_head {
        layout.labels.push(detached_head);
    }
    for (index, planned_label) in planned_labels.into_iter().enumerate() {
        let icon = planned_label
            .icon
            .map(|icon| (icon.name(), planned_label.text_color));
        let text = (!planned_label.text.is_empty())
            .then(|| shape(planned_label.text, planned_label.text_color));
        let presentation = LabelPresentation::chip(icon, text);
        if index == 0
            && let Some(warning_width) = detached_head_width
        {
            layout.warning_range =
                Some(Pixels::ZERO..warning_width + CHIP_GAP + presentation.width);
        }
        layout.labels.push(presentation);
    }
    if hidden_count > 0 {
        let text = SharedString::from(format!("+{hidden_count}"));
        layout
            .labels
            .push(LabelPresentation::chip(None, Some(shape(text, foreground))));
    }
    layout.width = presentations_width(&layout.labels);
    layout
}

fn presentations_width(labels: &[LabelPresentation]) -> Pixels {
    if labels.is_empty() {
        return Pixels::ZERO;
    }
    labels.iter().map(|label| label.width).sum::<Pixels>() + CHIP_GAP * (labels.len() - 1)
}

fn compact_plan(groups: &[RefLabelGroup], compact: bool) -> (&[RefLabelGroup], usize) {
    let Some(first) = groups.first() else {
        return (groups, 0);
    };
    if !compact {
        return (groups, 0);
    }
    let total: usize = groups.iter().map(|group| group.labels.len()).sum();
    (
        groups.get(..1).unwrap_or_default(),
        total.saturating_sub(first.labels.len()),
    )
}

fn plan_reference_labels(
    groups: &[RefLabelGroup],
    available_width: Pixels,
    compact: bool,
    foreground: Hsla,
    strong: Hsla,
    current_branch: Option<&str>,
    measure: &dyn Fn(&str) -> Pixels,
) -> Vec<PlannedLabel> {
    let mut labels = Vec::new();
    let mut references_width = Pixels::ZERO;
    for (index, group) in groups.iter().enumerate() {
        let gap = if labels.is_empty() {
            Pixels::ZERO
        } else {
            CHIP_GAP
        };
        let is_last = index + 1 == groups.len();
        let icon = group_icon(group);
        let text_color = group_text_color(group, foreground, strong, current_branch);
        let remaining_width = available_width - references_width - gap;
        if !labels.is_empty() && remaining_width <= Pixels::ZERO {
            let hidden: usize = groups[index..].iter().map(|group| group.labels.len()).sum();
            labels.push(plus_label(hidden, foreground));
            break;
        }
        let text_limit = if is_last || labels.is_empty() {
            remaining_width - chip_chrome(icon)
        } else {
            MAX_LABEL_WIDTH - chip_chrome(icon)
        }
        .min(MAX_LABEL_WIDTH - chip_chrome(icon));
        let text = shorten_ref_name(&group.name, text_limit, measure);
        let label_width = planned_label_width(icon, text.as_ref(), &group.name, measure);
        if !compact && references_width + gap + label_width > available_width && !labels.is_empty()
        {
            let hidden: usize = groups[index..].iter().map(|group| group.labels.len()).sum();
            labels.push(plus_label(hidden, foreground));
            break;
        }
        labels.push(PlannedLabel {
            text,
            icon: Some(icon),
            text_color,
        });
        references_width += gap + label_width;
    }
    labels
}

fn shorten_ref_name(
    ref_name: &SharedString,
    available_width: Pixels,
    measure: &dyn Fn(&str) -> Pixels,
) -> SharedString {
    if measure(ref_name.as_ref()) <= available_width || ref_name.chars().count() <= MAX_LENGTH {
        return ref_name.clone();
    }
    let mut name = ref_name.to_string();
    if let Some(separator_index) = name.find(SEPARATOR)
        && name[..separator_index].chars().count() > TWO_DOTS.len()
    {
        name = format!("{TWO_DOTS}{}", &name[separator_index..]);
    }
    if available_width > Pixels::ZERO {
        return shorten_text_to_fit(&name, available_width, measure).into();
    }
    shorten_text_with_ellipsis(&name, MAX_LENGTH).into()
}

fn shorten_text_to_fit(
    text: &str,
    available_width: Pixels,
    measure: &dyn Fn(&str) -> Pixels,
) -> String {
    if measure(text) <= available_width {
        return text.to_string();
    }
    for max_length in (MAX_LENGTH + 1..=text.chars().count()).rev() {
        let shortened = shorten_text_with_ellipsis(text, max_length);
        if measure(&shortened) <= available_width {
            return shortened;
        }
    }
    shorten_text_with_ellipsis(text, MAX_LENGTH)
}

fn shorten_text_with_ellipsis(text: &str, max_length: usize) -> String {
    if text.chars().count() <= max_length {
        return text.to_string();
    }
    let prefix_length = max_length.saturating_sub(ELLIPSIS.chars().count());
    let prefix_end = text
        .char_indices()
        .nth(prefix_length)
        .map_or(text.len(), |(index, _)| index);
    format!("{}{ELLIPSIS}", &text[..prefix_end])
}

pub(crate) fn paint_ref_labels(
    layout: &RefLabelsLayout,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if layout.labels.is_empty() {
        return;
    }
    let row_height = bounds.size.height;
    let labels_height = layout.height();
    let top = bounds.origin.y + ((row_height - labels_height) / 2.).floor();
    let baseline = ((labels_height - layout.font_height) / 2.).floor() + layout.ascent;
    let chip_fill = window_fills(cx).open;
    let mut x = bounds.origin.x;
    for label in &layout.labels {
        let chip_start = x;
        let mut content_x = x;
        if label.chip {
            let chip_bounds = Bounds::new(point(x, top), size(label.width, labels_height));
            let mut quad = fill(chip_bounds, chip_fill);
            quad.corner_radii = Corners::all(GLASS_RADIUS_XSMALL);
            window.paint_quad(quad);
            content_x += CHIP_HORIZONTAL_PADDING;
        }
        if let Some((icon, color)) = label.icon {
            let dimension = icon_size(icon);
            let icon_origin = point(content_x, top + ((labels_height - dimension) / 2.).floor());
            window
                .paint_svg(
                    Bounds::new(icon_origin, size(dimension, dimension)),
                    icon.path().into(),
                    None,
                    TransformationMatrix::unit(),
                    color,
                    cx,
                )
                .log_err();
            content_x += dimension;
            if label.text.is_some() {
                content_x += ICON_TEXT_GAP;
            }
        }
        if let Some(text) = &label.text {
            let text_origin = point(content_x, top + baseline - text.ascent);
            text.paint(
                text_origin,
                text.ascent + text.descent,
                TextAlign::Left,
                None,
                window,
                cx,
            )
            .log_err();
        }
        x = chip_start + label.width + CHIP_GAP;
    }
}

pub(crate) fn references_tooltip(
    labels: Vec<RefLabel>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyView {
    cx.new(|_| ReferencesTooltip { labels }).into()
}

struct ReferencesTooltip {
    labels: Vec<RefLabel>,
}

impl Render for ReferencesTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let icon_color = colors.text_muted;
        let placeholder_color = colors.text_placeholder;
        let font_size = TextSize::Default.pixels(cx);
        let grouped = group_by_kind(self.labels.iter().take(REFS_LIMIT).cloned());

        let mut rows = Vec::new();
        for (kind, labels) in grouped {
            let icon = if kind.is_branch() {
                IconName::GitBranch
            } else {
                IconName::TagLabel
            };
            let last_index = labels.len().saturating_sub(1);
            for (index, label) in labels.iter().enumerate() {
                let leading = if index == 0 {
                    div()
                        .flex_none()
                        .w(TOOLTIP_ICON_SIZE)
                        .h(TOOLTIP_ICON_SIZE)
                        .child(
                            Icon::new(icon)
                                .size(IconSize::Medium)
                                .color(Color::Custom(icon_color)),
                        )
                        .into_any_element()
                } else {
                    empty_tooltip_icon()
                };
                let ending = if index == last_index { "" } else { "," };
                rows.push(reference_row(
                    leading,
                    format!("{}{ending}", label.name).into(),
                    None,
                ));
            }
        }
        let hidden_count = self.labels.len().saturating_sub(REFS_LIMIT);
        if hidden_count > 0 {
            rows.push(reference_row(
                empty_tooltip_icon(),
                format!("... {hidden_count} more in details pane").into(),
                Some(placeholder_color),
            ));
        }

        tooltip_container(cx, move |container, _| {
            container.child(v_flex().text_size(font_size).children(rows))
        })
    }
}

fn empty_tooltip_icon() -> AnyElement {
    div()
        .flex_none()
        .w(TOOLTIP_ICON_SIZE)
        .h(TOOLTIP_ICON_SIZE)
        .into_any_element()
}

fn reference_row(icon: AnyElement, text: SharedString, color: Option<Hsla>) -> Div {
    h_flex().gap(TOOLTIP_ICON_TEXT_GAP).child(icon).child(
        div()
            .when_some(color, |this, color| this.text_color(color))
            .child(text),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn label(name: &'static str, kind: RefLabelKind) -> RefLabel {
        RefLabel {
            name: SharedString::new_static(name),
            kind,
        }
    }

    fn group(name: &'static str, labels: Vec<RefLabel>) -> RefLabelGroup {
        simple_group(SharedString::new_static(name), labels)
    }

    fn context(
        current_branch: Option<&'static str>,
        upstreams: &[(&'static str, &'static str)],
    ) -> RefGroupingContext {
        RefGroupingContext {
            current_branch: current_branch.map(SharedString::new_static),
            upstreams: upstreams
                .iter()
                .map(|(local, upstream)| {
                    (
                        SharedString::new_static(local),
                        SharedString::new_static(upstream),
                    )
                })
                .collect(),
            remote_names: vec![SharedString::new_static("origin")],
        }
    }

    fn ten_pixels_per_character(text: &str) -> Pixels {
        px(text.chars().count() as f32 * 10.)
    }

    fn shorten(name: &'static str, available_width: f32) -> SharedString {
        shorten_ref_name(
            &SharedString::new_static(name),
            px(available_width),
            &ten_pixels_per_character,
        )
    }

    #[test]
    fn parse_ref_labels_decodes_git_decorations() {
        let remotes = [SharedString::new_static("origin")];
        let decorations = [
            "HEAD -> main",
            "origin/main",
            "origin/HEAD",
            "tag: v1.0",
            "refs/stash",
            "feature/x",
        ]
        .map(SharedString::new_static);
        assert_eq!(
            parse_ref_labels(&decorations, &remotes),
            vec![
                label("HEAD", RefLabelKind::Head),
                label("main", RefLabelKind::LocalBranch),
                label("origin/main", RefLabelKind::RemoteBranch),
                label("v1.0", RefLabelKind::Tag),
                label("refs/stash", RefLabelKind::Other),
                label("feature/x", RefLabelKind::LocalBranch),
            ]
        );
        assert_eq!(
            parse_ref_labels(&[SharedString::new_static("HEAD")], &remotes),
            vec![label("HEAD", RefLabelKind::Head)]
        );
    }

    #[test]
    fn labels_are_ordered_like_the_git_label_comparator() {
        let mut labels = vec![
            label("v2", RefLabelKind::Tag),
            label("origin/feature", RefLabelKind::RemoteBranch),
            label("feature10", RefLabelKind::LocalBranch),
            label("refs/stash", RefLabelKind::Other),
            label("origin/main", RefLabelKind::RemoteBranch),
            label("feature2", RefLabelKind::LocalBranch),
            label("main", RefLabelKind::LocalBranch),
            label("current", RefLabelKind::LocalBranch),
            label("HEAD", RefLabelKind::Head),
        ];
        labels.sort_by(|left, right| compare_ref_labels(left, right, Some("current")));
        assert_eq!(
            labels,
            vec![
                label("HEAD", RefLabelKind::Head),
                label("current", RefLabelKind::LocalBranch),
                label("main", RefLabelKind::LocalBranch),
                label("origin/main", RefLabelKind::RemoteBranch),
                label("feature2", RefLabelKind::LocalBranch),
                label("feature10", RefLabelKind::LocalBranch),
                label("origin/feature", RefLabelKind::RemoteBranch),
                label("v2", RefLabelKind::Tag),
                label("refs/stash", RefLabelKind::Other),
            ]
        );
    }

    #[test]
    fn tracked_pairs_form_groups_and_head_joins_the_first_group() {
        let labels = [
            label("v1", RefLabelKind::Tag),
            label("feature", RefLabelKind::LocalBranch),
            label("origin/feature", RefLabelKind::RemoteBranch),
            label("origin/main", RefLabelKind::RemoteBranch),
            label("main", RefLabelKind::LocalBranch),
            label("HEAD", RefLabelKind::Head),
        ];
        assert_eq!(
            group_ref_labels(
                &labels,
                &context(Some("main"), &[("main", "origin/main")]),
                false
            ),
            vec![
                group(
                    "origin & main",
                    vec![
                        label("HEAD", RefLabelKind::Head),
                        label("main", RefLabelKind::LocalBranch),
                        label("origin/main", RefLabelKind::RemoteBranch),
                    ]
                ),
                group(
                    "origin & feature",
                    vec![
                        label("feature", RefLabelKind::LocalBranch),
                        label("origin/feature", RefLabelKind::RemoteBranch),
                    ]
                ),
                group("", vec![label("v1", RefLabelKind::Tag)]),
            ]
        );
    }

    #[test]
    fn current_branch_without_tracked_pair_gets_its_own_group() {
        let labels = [
            label("main", RefLabelKind::LocalBranch),
            label("v1", RefLabelKind::Tag),
            label("feature", RefLabelKind::LocalBranch),
            label("HEAD", RefLabelKind::Head),
        ];
        assert_eq!(
            group_ref_labels(&labels, &context(Some("feature"), &[]), true),
            vec![
                group(
                    "feature",
                    vec![
                        label("HEAD", RefLabelKind::Head),
                        label("feature", RefLabelKind::LocalBranch),
                    ]
                ),
                group("main", vec![label("main", RefLabelKind::LocalBranch)]),
                group("v1", vec![label("v1", RefLabelKind::Tag)]),
            ]
        );
    }

    #[test]
    fn head_alone_on_a_branch_forms_an_unnamed_group() {
        assert_eq!(
            group_ref_labels(
                &[label("HEAD", RefLabelKind::Head)],
                &context(Some("main"), &[]),
                false
            ),
            vec![group("", vec![label("HEAD", RefLabelKind::Head)])]
        );
    }

    #[test]
    fn detached_head_group_comes_first() {
        let labels = [
            label("v1", RefLabelKind::Tag),
            label("HEAD", RefLabelKind::Head),
            label("feature", RefLabelKind::LocalBranch),
        ];
        let groups = group_ref_labels(&labels, &context(None, &[]), false);
        assert_eq!(
            groups,
            vec![
                RefLabelGroup {
                    name: SharedString::new_static("Detached HEAD"),
                    labels: vec![label("HEAD", RefLabelKind::Head)],
                    is_detached_head: true,
                },
                group("feature", vec![label("feature", RefLabelKind::LocalBranch)]),
                group("", vec![label("v1", RefLabelKind::Tag)]),
            ]
        );
        assert_eq!(group_icon(&groups[0]), LabelIcon::Branch);
        assert_eq!(group_icon(&groups[1]), LabelIcon::Branch);
        assert_eq!(group_icon(&groups[2]), LabelIcon::Tag);
    }

    #[test]
    fn compact_mode_shows_the_first_group_and_counts_the_other_labels() {
        let labels = [
            label("v1", RefLabelKind::Tag),
            label("feature", RefLabelKind::LocalBranch),
            label("origin/main", RefLabelKind::RemoteBranch),
            label("main", RefLabelKind::LocalBranch),
            label("HEAD", RefLabelKind::Head),
        ];
        let groups = group_ref_labels(
            &labels,
            &context(Some("main"), &[("main", "origin/main")]),
            false,
        );
        let (visible, hidden) = compact_plan(&groups, true);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].name, "origin & main");
        assert_eq!(visible[0].labels.len(), 3);
        assert_eq!(hidden, 2);
        let (all, no_hidden) = compact_plan(&groups, false);
        assert_eq!(all.len(), 3);
        assert_eq!(no_hidden, 0);

        let labels = [
            label("origin/feature", RefLabelKind::RemoteBranch),
            label("feature", RefLabelKind::LocalBranch),
            label("main", RefLabelKind::LocalBranch),
        ];
        let groups = group_ref_labels(
            &labels,
            &context(Some("main"), &[("feature", "origin/feature")]),
            false,
        );
        let (visible, hidden) = compact_plan(&groups, true);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].name, "main");
        assert_eq!(hidden, 2);
    }

    #[test]
    fn tag_group_names_are_hidden_unless_requested() {
        let labels = [
            label("v2", RefLabelKind::Tag),
            label("v1", RefLabelKind::Tag),
        ];
        let no_branch = context(None, &[]);
        assert_eq!(
            group_ref_labels(&labels, &no_branch, false),
            vec![
                group("", vec![label("v1", RefLabelKind::Tag)]),
                group("", vec![label("v2", RefLabelKind::Tag)]),
            ]
        );
        assert_eq!(
            group_ref_labels(&labels, &no_branch, true),
            vec![
                group("v1", vec![label("v1", RefLabelKind::Tag)]),
                group("v2", vec![label("v2", RefLabelKind::Tag)]),
            ]
        );
    }

    #[test]
    fn groups_pick_one_branch_or_tag_icon() {
        let tracked = group(
            "origin & main",
            vec![
                label("HEAD", RefLabelKind::Head),
                label("main", RefLabelKind::LocalBranch),
                label("origin/main", RefLabelKind::RemoteBranch),
            ],
        );
        assert_eq!(group_icon(&tracked), LabelIcon::Branch);
        let tags = group(
            "",
            vec![
                label("v1", RefLabelKind::Tag),
                label("v2", RefLabelKind::Tag),
                label("refs/stash", RefLabelKind::Other),
            ],
        );
        assert_eq!(group_icon(&tags), LabelIcon::Tag);
    }

    #[test]
    fn long_label_names_are_capped_at_a_hundred_and_fifty_pixels() {
        let long = group(
            "feature/very-long-branch-name-for-testing",
            vec![label(
                "feature/very-long-branch-name-for-testing",
                RefLabelKind::LocalBranch,
            )],
        );
        let five_pixels_per_character = |text: &str| px(text.chars().count() as f32 * 5.);
        let planned = plan_reference_labels(
            &[long],
            px(500.),
            false,
            Hsla::black(),
            Hsla::white(),
            None,
            &five_pixels_per_character,
        );
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].icon, Some(LabelIcon::Branch));
        assert_eq!(planned[0].text_color, Hsla::black());
        assert!(
            planned_label_width(
                LabelIcon::Branch,
                planned[0].text.as_ref(),
                "",
                &five_pixels_per_character
            ) <= MAX_LABEL_WIDTH
        );
    }

    #[test]
    fn labels_that_do_not_fit_show_the_count_of_the_hidden_ones() {
        let groups = [
            group("main", vec![label("main", RefLabelKind::LocalBranch)]),
            group("feature", vec![label("feature", RefLabelKind::LocalBranch)]),
            group("release", vec![label("release", RefLabelKind::LocalBranch)]),
        ];
        let planned = plan_reference_labels(
            &groups,
            px(100.),
            false,
            Hsla::black(),
            Hsla::white(),
            None,
            &ten_pixels_per_character,
        );
        assert_eq!(planned.len(), 2);
        assert_eq!(planned[0].text, "main");
        assert_eq!(planned[1].text, "+2");
        assert_eq!(planned[1].icon, None);
        assert_eq!(planned[1].text_color, Hsla::black());

        let all = plan_reference_labels(
            &groups,
            px(1000.),
            false,
            Hsla::black(),
            Hsla::white(),
            None,
            &ten_pixels_per_character,
        );
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].text, "release");
    }

    #[test]
    fn shorten_ref_name_keeps_names_that_fit_or_are_short() {
        assert_eq!(
            shorten("feature/very-long-branch-name", 1000.),
            "feature/very-long-branch-name"
        );
        assert_eq!(shorten("short-name", 0.), "short-name");
    }

    #[test]
    fn shorten_ref_name_replaces_the_prefix_and_trims_to_the_available_width() {
        assert_eq!(
            shorten("feature/very-long-branch-name", 235.),
            "../very-long-branch-na\u{2026}"
        );
        assert_eq!(
            shorten("feature/very-long-branch-name", 150.),
            "../very-long-branch-n\u{2026}"
        );
        assert_eq!(
            shorten("feature/very-long-branch-name", 0.),
            "../very-long-branch-n\u{2026}"
        );
    }

    #[test]
    fn shorten_ref_name_keeps_a_short_prefix_before_the_separator() {
        assert_eq!(
            shorten("ab/cdefghijklmnopqrstuvwxyz", 0.),
            "ab/cdefghijklmnopqrst\u{2026}"
        );
        assert_eq!(
            shorten("abcdefghijklmnopqrstuvwxyz", -5.),
            "abcdefghijklmnopqrstu\u{2026}"
        );
    }
}
