use super::*;
use std::collections::HashMap;

fn numbered_marker_text_boxes(cx: &mut VisualTestContext) -> HashMap<String, (f32, f32, f32, f32)> {
    let scale = f64::from(cx.update(|window, _| window.scale_factor()));
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| {
                let text = node.value()?.to_string();
                let bounds = node.bounds()?;
                Some((
                    text,
                    (
                        (bounds.x0 / scale) as f32,
                        (bounds.y0 / scale) as f32,
                        (bounds.x1 / scale) as f32,
                        (bounds.y1 / scale) as f32,
                    ),
                ))
            })
            .collect()
    })
}

#[gpui::test]
fn numbered_list_markers_stand_on_one_line_with_a_gap(cx: &mut TestAppContext) {
    let items = 180;
    let source = (1..=items)
        .map(|index| format!("{index}. Sentence {index}\n"))
        .collect::<String>();
    let markdown = answer(cx, &source);
    let cx = show_answer(markdown, cx);
    cx.simulate_resize(size(px(900.), px(5000.)));
    cx.run_until_parked();

    let line_height = cx.update(|_, cx| AgentText::Message.row_height(cx));
    let item_bounds = cx.debug_bounds_with_prefix("markdown-list-item-");
    assert_eq!(item_bounds.len(), items, "every list item is rendered");
    for (name, bounds) in &item_bounds {
        assert!(
            bounds.size.height <= line_height + px(0.5),
            "{name} is {:.1} px high instead of one line",
            bounds.size.height.as_f32()
        );
    }

    let boxes = numbered_marker_text_boxes(cx);
    for index in 1..=items {
        let marker_label = format!("{index}.");
        let marker = boxes
            .get(&marker_label)
            .unwrap_or_else(|| panic!("the marker {marker_label} is readable"));
        let marker_height = marker.3 - marker.1;
        assert!(
            marker_height <= line_height.as_f32() + 0.5,
            "{marker_label} wraps into {marker_height:.1} px"
        );

        let sentence_label = format!("Sentence {index}");
        let sentence = boxes
            .get(&sentence_label)
            .unwrap_or_else(|| panic!("the text {sentence_label} is readable"));
        let gap = sentence.0 - marker.2;
        assert!(
            gap >= 3.5,
            "{marker_label} touches its text: only {gap:.1} px before {sentence_label}"
        );
    }
}

#[gpui::test]
fn numbered_list_text_shares_one_column_across_digit_counts(cx: &mut TestAppContext) {
    let lists = [
        (1u64, 10u64, "First"),
        (98u64, 110u64, "Second"),
        (111u64, 188u64, "Third"),
    ];
    let mut source = String::new();
    for (start, end, name) in lists {
        for index in start..=end {
            source.push_str(&format!("{index}. {name} {index}\n"));
        }
        source.push_str("\nA paragraph between the lists.\n\n");
    }
    let markdown = answer(cx, &source);
    let cx = show_answer(markdown, cx);
    cx.simulate_resize(size(px(900.), px(4000.)));
    cx.run_until_parked();

    let boxes = numbered_marker_text_boxes(cx);
    for (start, end, name) in lists {
        let first_label = format!("{name} {start}");
        let first = boxes
            .get(&first_label)
            .unwrap_or_else(|| panic!("the text {first_label} is readable"));
        for index in start + 1..=end {
            let label = format!("{name} {index}");
            let bounds = boxes
                .get(&label)
                .unwrap_or_else(|| panic!("the text {label} is readable"));
            assert!(
                (bounds.0 - first.0).abs() <= 0.5,
                "{label} starts at {:.1} px instead of {:.1} px",
                bounds.0,
                first.0
            );
        }
    }
}
