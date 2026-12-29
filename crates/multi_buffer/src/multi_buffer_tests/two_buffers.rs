use super::*;

/// Two buffers, shown whole one after the other.
fn two_buffers(
    first: &str,
    second: &str,
    cx: &mut App,
) -> (Entity<MultiBuffer>, Entity<Buffer>, Entity<Buffer>) {
    let first = cx.new(|cx| Buffer::local(first, cx));
    let second = cx.new(|cx| Buffer::local(second, cx));
    let multibuffer = cx.new(|_| MultiBuffer::new(Capability::ReadWrite));
    multibuffer.update(cx, |multibuffer, cx| {
        for (index, buffer) in [&first, &second].into_iter().enumerate() {
            let whole = Point::zero()..buffer.read(cx).max_point();
            multibuffer.set_excerpts_for_path(
                PathKey::sorted(index as u64),
                buffer.clone(),
                [whole],
                0,
                cx,
            );
        }
    });
    (multibuffer, first, second)
}

fn two_buffer_multibuffer(cx: &mut App) -> (Entity<MultiBuffer>, Entity<Buffer>, Entity<Buffer>) {
    two_buffers("alpha\nbeta", "gamma\ndelta", cx)
}

fn recorded_events(multibuffer: &Entity<MultiBuffer>, cx: &mut App) -> Arc<RwLock<Vec<Event>>> {
    let events = Arc::new(RwLock::new(Vec::new()));
    let recorded = events.clone();
    cx.subscribe(multibuffer, move |_, event: &Event, _| {
        recorded.write().push(event.clone())
    })
    .detach();
    events
}

#[gpui::test]
fn test_edits_reach_the_buffers_unless_the_multibuffer_is_read_only(cx: &mut App) {
    let (multibuffer, first, second) = two_buffer_multibuffer(cx);
    let events = recorded_events(&multibuffer, cx);
    multibuffer.update(cx, |multibuffer, cx| {
        multibuffer.edit(
            [(MultiBufferOffset(13)..MultiBufferOffset(13), "!")],
            None,
            cx,
        );
    });
    assert_eq!(first.read(cx).text(), "alpha\nbeta");
    assert_eq!(second.read(cx).text(), "ga!mma\ndelta");
    assert!(multibuffer.read(cx).is_dirty(cx));
    let second_id = second.read(cx).remote_id();
    assert!(events.read().iter().any(|event| matches!(
        event,
        Event::BuffersEdited { buffer_ids } if buffer_ids.contains(&second_id)
    )));

    for capability in [Capability::ReadOnly, Capability::Read] {
        let buffer = cx.new(|cx| Buffer::local("abc", cx));
        let locked = cx.new(|_| MultiBuffer::new(capability));
        locked.update(cx, |locked, cx| {
            locked.set_excerpts_for_path(
                PathKey::sorted(0),
                buffer.clone(),
                [Point::zero()..Point::new(0, 3)],
                0,
                cx,
            );
            locked.edit(
                [(MultiBufferOffset(0)..MultiBufferOffset(0), "X")],
                None,
                cx,
            );
        });
        assert!(locked.read(cx).read_only(), "{capability:?}");
        assert_eq!(buffer.read(cx).text(), "abc", "{capability:?}");
    }
}

#[gpui::test]
fn test_text_is_found_and_converted_across_buffers(cx: &mut App) {
    let (multibuffer, _, second) = two_buffer_multibuffer(cx);
    let snapshot = multibuffer.read(cx).snapshot(cx);

    assert!(snapshot.contains_str_at(MultiBufferOffset(11), "gamma"));
    assert!(!snapshot.contains_str_at(MultiBufferOffset(0), "gamma"));
    assert_eq!(
        snapshot.offset_to_point_utf16(MultiBufferOffset(13)),
        PointUtf16::new(2, 2)
    );
    assert_eq!(
        snapshot.prev_non_blank_row(MultiBufferRow(3)),
        Some(MultiBufferRow(2))
    );
    assert_eq!(snapshot.prev_non_blank_row(MultiBufferRow(0)), None);

    multibuffer.update(cx, |multibuffer, cx| {
        multibuffer.edit_non_coalesce(
            [(MultiBufferOffset(11)..MultiBufferOffset(11), "!")],
            None,
            cx,
        );
    });
    assert_eq!(second.read(cx).text(), "!gamma\ndelta");
}

#[gpui::test]
fn test_positions_are_converted_to_the_utf16_ones_of_language_servers(cx: &mut App) {
    let (multibuffer, _, _) = two_buffers("é😀\n    x", "\ty\n  ", cx);
    let snapshot = multibuffer.read(cx).snapshot(cx);
    let utf16 = |offset| MultiBufferOffsetUtf16(OffsetUtf16(offset));

    for (offset, offset_utf16, point, point_utf16) in [
        (6, 3, Point::new(0, 6), PointUtf16::new(0, 3)),
        (14, 11, Point::new(2, 1), PointUtf16::new(2, 1)),
    ] {
        let offset = MultiBufferOffset(offset);
        assert_eq!(snapshot.offset_to_offset_utf16(offset), utf16(offset_utf16));
        assert_eq!(snapshot.offset_utf16_to_offset(utf16(offset_utf16)), offset);
        assert_eq!(snapshot.point_to_point_utf16(point), point_utf16);
        assert_eq!(snapshot.point_utf16_to_point(point_utf16), point);
        assert_eq!(snapshot.point_utf16_to_offset(point_utf16), offset);
        assert_eq!(snapshot.point_to_offset_utf16(point), utf16(offset_utf16));
    }
    let inside_the_emoji = utf16(2);
    assert_eq!(
        snapshot.clip_offset_utf16(inside_the_emoji, Bias::Left),
        utf16(1)
    );
    assert_eq!(
        snapshot.clip_offset_utf16(inside_the_emoji, Bias::Right),
        utf16(3)
    );
    assert_eq!(
        snapshot.clip_point_utf16(Unclipped(PointUtf16::new(0, 2)), Bias::Left),
        PointUtf16::new(0, 1)
    );
    assert_eq!(snapshot.line_len_utf16(MultiBufferRow(0)), 3);
}

#[gpui::test]
fn test_lines_and_buffers_are_looked_up_across_excerpts(cx: &mut App) {
    let (multibuffer, first, second) = two_buffers("é😀\n    x", "\ty\n  ", cx);
    let snapshot = multibuffer.read(cx).snapshot(cx);
    let first_id = first.read(cx).remote_id();
    let second_id = second.read(cx).remote_id();

    assert!(snapshot.is_line_blank(MultiBufferRow(3)));
    assert!(!snapshot.is_line_blank(MultiBufferRow(2)));
    assert!(snapshot.is_line_whitespace_upto(MultiBufferOffset(14)));
    assert!(!snapshot.is_line_whitespace_upto(MultiBufferOffset(15)));
    assert_eq!(
        snapshot.indent_size_for_line(MultiBufferRow(1)),
        IndentSize::spaces(4)
    );
    assert_eq!(
        snapshot.indent_size_for_line(MultiBufferRow(2)),
        IndentSize::tab()
    );
    assert_eq!(
        snapshot.path_for_buffer(second_id),
        Some(&PathKey::sorted(1))
    );
    assert_eq!(
        snapshot.range_for_buffer(second_id),
        Some(Point::new(2, 0)..Point::new(3, 2))
    );
    let previous = snapshot
        .excerpt_before(snapshot.anchor_before(MultiBufferOffset(14)))
        .expect("the first excerpt is before the second");
    assert_eq!(previous.context.start.buffer_id, first_id);
    assert!(snapshot.excerpt_before(Anchor::Min).is_none());
    let (buffer, anchor) = multibuffer
        .read(cx)
        .text_anchor_for_position(MultiBufferOffset(14), cx)
        .expect("the position is in the second buffer");
    assert_eq!(buffer, second);
    assert_eq!(anchor.to_offset(&second.read(cx).snapshot()), 1);
}

#[gpui::test]
fn test_a_multibuffer_of_one_buffer_reads_like_that_buffer(cx: &mut App) {
    let buffer = cx.new(|cx| Buffer::local("abc\ndef", cx));
    let multibuffer = cx.new(|cx| MultiBuffer::singleton(buffer.clone(), cx));
    let snapshot = multibuffer.read(cx).snapshot(cx);

    assert!(multibuffer.read(cx).is_singleton());
    assert!(snapshot.is_singleton());
    assert_eq!(multibuffer.read(cx).as_singleton(), Some(buffer.clone()));
    assert_eq!(
        snapshot.as_singleton().map(|buffer| buffer.remote_id()),
        Some(buffer.read(cx).remote_id())
    );
    assert_eq!(
        snapshot.chars_at(MultiBufferOffset(2)).collect::<String>(),
        "c\ndef"
    );
}

#[gpui::test]
fn test_positions_in_the_second_buffer_are_mapped_into_it(cx: &mut App) {
    let (multibuffer, first, second) = two_buffer_multibuffer(cx);
    let snapshot = multibuffer.read(cx).snapshot(cx);

    let (buffer, point) = snapshot
        .point_to_buffer_point(Point::new(3, 4))
        .expect("the point is shown");
    assert_eq!(buffer.remote_id(), second.read(cx).remote_id());
    assert_eq!(point, Point::new(1, 4));
    assert!(
        snapshot
            .anchor_before(MultiBufferOffset(13))
            .is_valid(&snapshot)
    );

    let end = snapshot.len();
    multibuffer.update(cx, |multibuffer, cx| {
        multibuffer.edit([(end..end, "!")], None, cx);
    });
    assert_eq!(first.read(cx).text(), "alpha\nbeta");
    assert_eq!(second.read(cx).text(), "gamma\ndelta!");
}

#[gpui::test]
fn test_clearing_a_multibuffer_reports_the_removed_buffers(cx: &mut App) {
    let (multibuffer, first, second) = two_buffer_multibuffer(cx);
    let events = recorded_events(&multibuffer, cx);

    multibuffer.update(cx, |multibuffer, cx| multibuffer.clear(cx));

    let removed = events.read().iter().find_map(|event| match event {
        Event::BuffersRemoved { removed_buffer_ids } => Some(removed_buffer_ids.clone()),
        _ => None,
    });
    let removed = removed.expect("the removal is reported");
    assert_eq!(removed.len(), 2);
    assert!(removed.contains(&first.read(cx).remote_id()));
    assert!(removed.contains(&second.read(cx).remote_id()));
    assert!(multibuffer.read(cx).is_empty());
    assert_eq!(multibuffer.read(cx).snapshot(cx).text(), "");
}

#[gpui::test]
fn test_a_forgotten_transaction_cannot_be_undone(cx: &mut App) {
    let (multibuffer, first, _) = two_buffer_multibuffer(cx);
    let edit_in_transaction = |text: &'static str, cx: &mut App| {
        multibuffer.update(cx, |multibuffer, cx| multibuffer.start_transaction(cx));
        first.update(cx, |buffer, cx| buffer.edit([(0..0, text)], None, cx));
        multibuffer
            .update(cx, |multibuffer, cx| multibuffer.end_transaction(cx))
            .expect("the transaction has an edit")
    };
    assert_eq!(multibuffer.read(cx).last_transaction_id(cx), None);

    let undoable = edit_in_transaction("1", cx);
    assert_eq!(multibuffer.read(cx).last_transaction_id(cx), Some(undoable));
    let events = recorded_events(&multibuffer, cx);
    multibuffer.update(cx, |multibuffer, cx| multibuffer.undo(cx));
    assert!(events.read().iter().any(|event| matches!(
        event,
        Event::TransactionUndone { transaction_id } if *transaction_id == undoable
    )));

    let forgotten = edit_in_transaction("2", cx);
    multibuffer.update(cx, |multibuffer, cx| {
        multibuffer.forget_transaction(forgotten, cx)
    });
    assert_eq!(
        multibuffer.update(cx, |multibuffer, cx| multibuffer.undo(cx)),
        None
    );
    assert_eq!(first.read(cx).text(), "2alpha\nbeta");
}

#[gpui::test]
fn test_ranges_are_split_and_refused_at_the_edges_of_excerpts(cx: &mut App) {
    let (multibuffer, first, second) = two_buffer_multibuffer(cx);
    let snapshot = multibuffer.read(cx).snapshot(cx);
    let first_snapshot = first.read(cx).snapshot();
    let second_snapshot = second.read(cx).snapshot();

    let split = snapshot
        .range_to_buffer_ranges(MultiBufferOffset(5)..MultiBufferOffset(17))
        .into_iter()
        .map(|range| (range.0.remote_id(), range.1))
        .collect::<Vec<_>>();
    assert_eq!(
        split,
        [
            (
                first_snapshot.remote_id(),
                BufferOffset(5)..BufferOffset(10)
            ),
            (
                second_snapshot.remote_id(),
                BufferOffset(0)..BufferOffset(6)
            ),
        ]
    );

    let across =
        snapshot.anchor_before(MultiBufferOffset(2))..snapshot.anchor_before(MultiBufferOffset(12));
    assert!(
        snapshot
            .anchor_range_to_buffer_anchor_range(across)
            .is_none()
    );
    assert!(
        snapshot
            .excerpt_containing(MultiBufferOffset(5)..MultiBufferOffset(12))
            .is_none()
    );
    let mixed = first_snapshot.anchor_before(Point::new(0, 1))
        ..second_snapshot.anchor_before(Point::new(0, 1));
    assert!(snapshot.anchor_range_in_buffer(mixed).is_none());

    let location = |path: u64| {
        multibuffer
            .read(cx)
            .location_for_path(&PathKey::sorted(path), cx)
            .map(|anchor| anchor.to_offset(&snapshot))
    };
    assert_eq!(location(1), Some(MultiBufferOffset(11)));
    assert_eq!(location(9), None);
}

#[gpui::test]
fn test_anchors_outside_the_shown_lines_are_not_resolved(cx: &mut App) {
    let buffer = cx.new(|cx| Buffer::local("alpha\nbeta", cx));
    let multibuffer = cx.new(|_| MultiBuffer::new(Capability::ReadWrite));
    multibuffer.update(cx, |multibuffer, cx| {
        multibuffer.set_excerpts_for_path(
            PathKey::sorted(0),
            buffer.clone(),
            [Point::new(0, 0)..Point::new(0, 2)],
            0,
            cx,
        );
    });
    let snapshot = multibuffer.read(cx).snapshot(cx);
    let buffer_snapshot = buffer.read(cx).snapshot();
    let shown = buffer_snapshot.anchor_before(Point::new(0, 1));
    let hidden = buffer_snapshot.anchor_before(Point::new(1, 1));

    assert!(snapshot.anchor_in_excerpt(shown).is_some());
    assert!(snapshot.anchor_in_excerpt(hidden).is_none());
    assert!(
        snapshot
            .buffer_anchor_range_to_anchor_range(shown..hidden)
            .is_none()
    );
    let visible = snapshot.text_anchors_to_visible_anchors([shown, hidden]);
    assert_eq!(
        visible.iter().map(Option::is_some).collect::<Vec<_>>(),
        [true, false]
    );
}
