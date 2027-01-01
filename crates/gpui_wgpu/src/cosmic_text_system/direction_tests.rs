use super::tests::{SEPARATORS, layout_text, text_system};
use super::*;

#[test]
fn layout_line_with_mixed_direction_paragraphs() -> Result<()> {
    let text_system = text_system()?;

    for separator in SEPARATORS {
        for text in [
            format!("\u{05d0}{separator}A"),
            format!("A{separator}\u{05d0}"),
        ] {
            let layout = layout_text(&text_system, &text)?;

            assert_eq!(layout.len, text.len(), "{text:?}");
            assert!(layout.width > Pixels::ZERO, "{text:?}");
            assert!(
                layout.runs.iter().any(|run| !run.glyphs.is_empty()),
                "{text:?}"
            );
        }
    }

    Ok(())
}

#[test]
fn layout_line_with_separators_at_line_edges() -> Result<()> {
    let text_system = text_system()?;

    for text in [
        "\u{001c}",
        "\u{001c}\u{001c}",
        "\u{001c}\u{05d0}",
        "\u{05d0}\u{001c}",
        "\u{05d0}\u{001c}\u{001c}A",
        "\u{001c}\u{05d0}\u{001c}A\u{001c}",
    ] {
        let layout = layout_text(&text_system, text)?;
        assert_eq!(layout.len, text.len(), "{text:?}");
    }

    Ok(())
}

/// Glyph indices must stay absolute and positions ordered across segment
/// boundaries, otherwise cursor placement and hit testing desync. Uses
/// single-direction text so visual order matches logical order.
#[test]
fn layout_line_keeps_indices_and_positions_ordered_across_paragraphs() -> Result<()> {
    let text_system = text_system()?;
    let text = "ab\u{001c}cd\u{2029}ef";
    let layout = layout_text(&text_system, text)?;

    let glyphs: Vec<_> = layout.runs.iter().flat_map(|run| &run.glyphs).collect();
    assert!(!glyphs.is_empty());

    for glyph in &glyphs {
        assert!(glyph.index < text.len(), "{:?}", glyph.index);
        assert!(text.is_char_boundary(glyph.index), "{:?}", glyph.index);
    }
    for pair in glyphs.windows(2) {
        assert!(pair[0].index < pair[1].index);
        assert!(pair[0].position.x <= pair[1].position.x);
    }

    // Every segment contributes width, so the whole line is wider than its
    // leading paragraph alone.
    assert!(layout.width > layout_text(&text_system, "ab")?.width);
    Ok(())
}

/// A font run boundary that does not line up with a paragraph boundary must
/// still be clipped to the right segments.
#[test]
fn layout_line_with_font_run_straddling_a_separator() -> Result<()> {
    let text_system = text_system()?;
    let font_id = text_system.font_id(&gpui::font("IBM Plex Sans"))?;
    let text = "ab\u{001c}\u{05d0}\u{05d1}";

    // The run boundary falls inside the trailing RTL paragraph.
    let runs = [
        FontRun {
            len: "ab\u{001c}\u{05d0}".len(),
            font_id,
        },
        FontRun {
            len: "\u{05d1}".len(),
            font_id,
        },
    ];
    let layout = text_system.layout_line(text, gpui::px(14.0), &runs);

    assert_eq!(layout.len, text.len());
    assert!(layout.width > Pixels::ZERO);
    Ok(())
}

/// Lines with no separator take the fast path and must be shaped exactly as
/// they were before paragraph splitting existed.
#[test]
fn layout_line_without_separators_takes_fast_path() -> Result<()> {
    let text_system = text_system()?;

    for text in [
        "hello world",
        "\u{05d0}\u{05d1}\u{05d2}",
        "mixed \u{05d0}\u{05d1}",
    ] {
        assert!(!contains_paragraph_separator(text), "{text:?}");
        let layout = layout_text(&text_system, text)?;
        assert_eq!(layout.len, text.len(), "{text:?}");
        assert!(layout.width > Pixels::ZERO, "{text:?}");
    }

    Ok(())
}

/// cosmic-text sums word widths to get a line's width but accumulates glyph
/// advances to position glyphs, so a trailing zero-advance glyph (here a
/// zero-width space) can land a few ulps past the width. When that glyph is a
/// wrap boundary, the row before it extends past the line's width, and hit
/// testing in that sliver used to panic (ZED-BW8, ZED-75K, ZED-81Z).
#[test]
fn index_for_position_past_line_width() -> Result<()> {
    let text_system = Arc::new(gpui::TextSystem::new(Arc::new(text_system()?)));
    let window_text_system = gpui::WindowTextSystem::new(text_system);
    let text: SharedString = "Warning: this will delete files\u{200b}".into();
    let runs = [gpui::TextRun {
        len: text.len(),
        font: gpui::font("IBM Plex Sans"),
        ..Default::default()
    }];
    let lines =
        window_text_system.shape_text(text, gpui::px(14.), &runs, Some(gpui::px(4.)), None)?;
    let line = &lines[0];
    let width = line.unwrapped_layout.width;
    let boundary_glyph = |row: usize| {
        let boundary = line.wrap_boundaries()[row];
        &line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix]
    };
    let row = (1..line.wrap_boundaries().len())
        .find(|row| boundary_glyph(*row).position.x > width)
        .expect("trailing zero-width space should be a wrap boundary past the line width");
    let row_start_x = f32::from(boundary_glyph(row - 1).position.x);
    let row_end = boundary_glyph(row);

    let mut x = f32::from(width) - row_start_x;
    while x + row_start_x < f32::from(width) {
        x = x.next_up();
    }
    assert!(gpui::px(x + row_start_x) < row_end.position.x);

    let line_height = gpui::px(20.);
    let position = gpui::point(gpui::px(x), line_height * row as f32 + gpui::px(1.));
    assert_eq!(
        line.index_for_position(position, line_height),
        Err(row_end.index)
    );
    Ok(())
}

#[test]
fn layout_line_records_rtl_direction_of_trailing_glyph() -> Result<()> {
    let text_system = text_system()?;
    for text in ["A\u{05d0}", "A\u{05d0}\u{05d1}"] {
        let layout = layout_text(&text_system, text)?;
        let trailing = layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .last()
            .expect("shaped glyph");
        assert!(trailing.is_rtl, "{text:?}");
        assert_eq!(
            layout.x_for_index(text.len()),
            trailing_left_edge(&layout, trailing),
            "{text:?}"
        );
    }
    Ok(())
}

fn trailing_left_edge(layout: &LineLayout, trailing: &gpui::ShapedGlyph) -> Pixels {
    let _ = trailing;
    let mut glyphs = layout
        .runs
        .iter()
        .rev()
        .flat_map(|run| run.glyphs.iter().rev());
    let last = glyphs.next().expect("shaped glyph");
    let mut left = last.position.x;
    let mut next = last.index;
    for glyph in glyphs {
        if glyph.is_rtl || glyph.index > next {
            left = glyph.position.x;
            next = glyph.index;
        } else {
            break;
        }
    }
    left
}

#[test]
fn paragraph_separator_detection() {
    for separator in SEPARATORS {
        assert!(is_paragraph_separator(*separator), "{separator:?}");
        assert!(contains_paragraph_separator(&format!("a{separator}b")));
    }

    for text in [
        "",
        "plain ascii",
        "\u{05d0}",
        "tab\there",
        "emoji \u{1f600}",
    ] {
        assert!(!contains_paragraph_separator(text), "{text:?}");
    }
}
