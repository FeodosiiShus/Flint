use super::*;

/// One heading and the column of `RedistributableColumnsState` it stands for.
struct Heading {
    column: usize,
    content: AnyElement,
    width: DefiniteLength,
}

impl GitGraph {
    /// The headings stand in the same boxes as the graph canvas and the table below, so that
    /// both are rounded to the pixel grid from the same edges.
    pub(super) fn render_headings(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let is_path_history = history_path(&self.log_source).is_some();
        let [graph_fraction, fractions @ ..] = self.preview_column_fractions(window, cx);
        let table_fraction = fractions.iter().sum::<f32>();
        let table_collapsed = table_fraction <= f32::EPSILON;
        let resize_info = HeaderResizeInfo::from_redistributable(&self.column_widths, cx);
        let table_offset = if is_path_history { 0 } else { 1 };
        let is_hidden =
            |column: usize| self.column_visibility.get(column).copied().unwrap_or(false);

        let table_headings = ["Description", "Author", "Date", "Commit"]
            .into_iter()
            .zip([
                "GIT_GRAPH_HEADER-Description",
                "GIT_GRAPH_HEADER-Author",
                "GIT_GRAPH_HEADER-Date",
                "GIT_GRAPH_HEADER-Commit",
            ])
            .zip(fractions)
            .enumerate()
            .filter(|(index, _)| !is_hidden(table_offset + index))
            .map(|(index, ((text, selector), fraction))| {
                let label = graph_header_label(text, selector, false);
                let content = if is_path_history && index == 0 {
                    h_flex()
                        .gap(px(8.))
                        .child(div().w(PATH_HISTORY_DOT_CELL_WIDTH).flex_none())
                        .child(label)
                        .into_any_element()
                } else {
                    label
                };
                let share = if table_collapsed {
                    0.25
                } else {
                    fraction / table_fraction
                };
                Heading {
                    column: table_offset + index,
                    content,
                    width: DefiniteLength::Fraction(share),
                }
            })
            .map(|heading| render_heading(heading, &resize_info, cx))
            .collect::<Vec<_>>();

        let graph_heading = (!is_path_history && !is_hidden(0)).then(|| {
            let width = if table_collapsed {
                DefiniteLength::from(self.graph_canvas_content_width())
            } else {
                DefiniteLength::Fraction(graph_fraction)
            };
            let heading = Heading {
                column: 0,
                content: graph_header_label("Graph", "GIT_GRAPH_HEADER-Graph", true),
                width: DefiniteLength::Fraction(1.),
            };
            div()
                .w(width)
                .min_w_0()
                .overflow_hidden()
                .child(render_heading(heading, &resize_info, cx))
        });

        h_flex()
            .h(ui::LIST_ROW_HEIGHT)
            .w_full()
            .px(px(8.))
            .border_b_1()
            .border_color(ui::separator_color(cx))
            .children(graph_heading)
            .child(
                div()
                    .map(|this| {
                        if table_collapsed {
                            this.flex_1()
                        } else {
                            this.w(DefiniteLength::Fraction(table_fraction))
                        }
                    })
                    .min_w_0()
                    .child(h_flex().w_full().children(table_headings)),
            )
    }
}

fn render_heading(heading: Heading, resize_info: &HeaderResizeInfo, cx: &App) -> Stateful<Div> {
    let Heading {
        column,
        content,
        width,
    } = heading;
    let is_resizable = resize_info
        .resize_behavior
        .as_slice()
        .get(column)
        .is_some_and(|behavior| behavior.is_resizable());
    let resize_info = resize_info.clone();
    div()
        .id(("git-graph-heading", column))
        .w(width)
        .px(px(8.))
        .whitespace_nowrap()
        .text_ellipsis()
        .overflow_hidden()
        .text_ui_sm(cx)
        .child(content)
        .when(is_resizable, |this| {
            this.on_click(move |event, window, cx| {
                if event.click_count() > 1 {
                    resize_info.reset_column(column, window, cx);
                }
            })
        })
}

fn graph_header_label(text: &'static str, selector: &'static str, truncate: bool) -> AnyElement {
    let label = Label::new(text).size(LabelSize::Small).color(Color::Muted);
    let label = if truncate { label.truncate() } else { label };
    div()
        .debug_selector(move || selector.into())
        .child(label)
        .into_any_element()
}
