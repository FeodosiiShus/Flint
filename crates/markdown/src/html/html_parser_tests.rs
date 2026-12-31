use gpui::FontWeight;
use pulldown_cmark::{Alignment, HeadingLevel};

use super::html_parser::*;

fn elements(source: &str) -> Vec<ParsedHtmlElement> {
    parse_html_block(source, 0..source.len())
        .map(|block| block.children)
        .unwrap_or_default()
}

fn first_text(source: &str) -> (String, Vec<HtmlHighlightStyle>) {
    let elements = elements(source);
    let contents = match elements.first() {
        Some(ParsedHtmlElement::Paragraph(paragraph)) => &paragraph.contents,
        Some(ParsedHtmlElement::Heading(heading)) => &heading.contents,
        _ => panic!("expected text in {source:?}"),
    };
    let Some(HtmlParagraphChunk::Text(text)) = contents.first() else {
        panic!("expected a text chunk in {source:?}");
    };
    (
        text.contents.to_string(),
        text.highlights
            .iter()
            .map(|(_, style)| style.clone())
            .collect(),
    )
}

#[test]
fn tags_and_styles_mark_their_text() {
    type Check = fn(&HtmlHighlightStyle) -> bool;
    let bold: Check = |style| style.weight == FontWeight::BOLD;
    let italic: Check = |style| style.italic;
    let oblique: Check = |style| style.oblique;
    let underline: Check = |style| style.underline;
    let strikethrough: Check = |style| style.strikethrough;
    for (source, check) in [
        ("<p><b>x</b></p>", bold),
        ("<p><i>x</i></p>", italic),
        ("<p><em>x</em></p>", oblique),
        ("<p><del>x</del></p>", strikethrough),
        ("<p><ins>x</ins></p>", underline),
        ("<p style=\"font-weight: bold\">x</p>", bold),
        ("<p style=\" FONT-Weight : BOLD \">x</p>", bold),
        ("<p style=\"font-weight: 600\">x</p>", |style| {
            style.weight == FontWeight(600.)
        }),
        ("<p style=\"font-weight: lighter\">x</p>", |style| {
            style.weight == FontWeight::THIN
        }),
        ("<p style=\"font-style: italic\">x</p>", italic),
        ("<p style=\"font-style: oblique\">x</p>", oblique),
        ("<p style=\"text-decoration: underline\">x</p>", underline),
        (
            "<p style=\"text-decoration: line-through\">x</p>",
            strikethrough,
        ),
        (
            "<p style=\"font-weight: bold; font-style: italic\">x</p>",
            |style| style.weight == FontWeight::BOLD && style.italic,
        ),
    ] {
        let (_, highlights) = first_text(source);
        assert!(highlights.iter().any(check), "{source}");
    }
    let (_, highlights) = first_text("<p style=\"font-style: normal; font-weight: normal\">x</p>");
    assert!(highlights.is_empty());
}

#[test]
fn each_heading_tag_has_its_level() {
    for (source, expected) in [
        ("<h1>x</h1>", HeadingLevel::H1),
        ("<h2>x</h2>", HeadingLevel::H2),
        ("<h3>x</h3>", HeadingLevel::H3),
        ("<h4>x</h4>", HeadingLevel::H4),
        ("<h5>x</h5>", HeadingLevel::H5),
        ("<h6>x</h6>", HeadingLevel::H6),
    ] {
        assert!(
            matches!(elements(source).as_slice(), [ParsedHtmlElement::Heading(heading)] if heading.level == expected),
            "{source}"
        );
    }
}

#[test]
fn elements_without_anything_to_show_are_skipped() {
    for source in [
        "<p></p>",
        "<h1></h1>",
        "<ul></ul>",
        "<blockquote></blockquote>",
        "<table><caption>Only a caption</caption></table>",
        "<img alt=\"no source\">",
        "<!-- hidden -->",
    ] {
        assert!(elements(source).is_empty(), "{source}");
    }
}

#[test]
fn unknown_wrappers_and_unclosed_tags_still_show_their_content() {
    for source in ["<div><p>x</p></div>", "<p>x", "<p><a>x</a></p>"] {
        assert_eq!(first_text(source).0, "x", "{source}");
    }
}

#[test]
fn a_list_numbers_its_ordered_items_and_ignores_other_children() {
    let parsed = elements("<ul><span>x</span><li>item</li></ul>");
    assert!(matches!(parsed.as_slice(), [ParsedHtmlElement::List(list)] if list.items.len() == 1));

    let parsed = elements("<ol><li>one</li><li>two</li></ol>");
    let [ParsedHtmlElement::List(list)] = parsed.as_slice() else {
        panic!("expected a list: {parsed:?}");
    };
    let types: Vec<_> = list
        .items
        .iter()
        .map(|item| item.item_type.clone())
        .collect();
    assert!(list.ordered);
    assert_eq!(
        types,
        [
            ParsedHtmlListItemType::Ordered(1),
            ParsedHtmlListItemType::Ordered(2)
        ]
    );
}

#[test]
fn an_ordered_list_numbers_only_its_items_when_other_children_precede_them() {
    let parsed = elements("<ol>\n  <p>Steps:</p>\n  <li>one</li>\n  <li>two</li>\n</ol>");
    let [ParsedHtmlElement::List(list)] = parsed.as_slice() else {
        panic!("expected a list: {parsed:?}");
    };
    let types: Vec<_> = list
        .items
        .iter()
        .map(|item| item.item_type.clone())
        .collect();
    assert!(list.ordered);
    assert_eq!(
        types,
        [
            ParsedHtmlListItemType::Ordered(1),
            ParsedHtmlListItemType::Ordered(2)
        ]
    );
}

#[test]
fn a_table_keeps_its_caption_and_ignores_invalid_spans() {
    let parsed = elements(
        "<table><caption>Title</caption><tbody>\
         <tr><td colspan=\"0\" rowspan=\"abc\">x</td><td colspan=\"3\" rowspan=\"2\">y</td></tr>\
         </tbody></table>",
    );
    let [ParsedHtmlElement::Table(table)] = parsed.as_slice() else {
        panic!("expected a table: {parsed:?}");
    };
    let spans: Vec<_> = table.body[0]
        .columns
        .iter()
        .map(|column| (column.col_span, column.row_span, column.alignment))
        .collect();
    assert_eq!(spans, [(1, 1, Alignment::None), (3, 2, Alignment::None)]);
    assert!(matches!(
        table.caption.as_deref(),
        Some([HtmlParagraphChunk::Text(text)]) if text.contents.as_ref() == "Title"
    ));
}

#[test]
fn a_table_limits_its_spans_to_the_html_standard_maximum() {
    for (col_span, row_span, expected) in [
        ("1000", "65534", (1000, 65534)),
        ("1001", "65535", (1000, 65534)),
        (
            &usize::MAX.to_string(),
            &usize::MAX.to_string(),
            (1000, 65534),
        ),
    ] {
        let source = format!(
            "<table><tbody><tr><td colspan=\"{col_span}\" rowspan=\"{row_span}\">x</td></tr></tbody></table>"
        );
        let parsed = elements(&source);
        let [ParsedHtmlElement::Table(table)] = parsed.as_slice() else {
            panic!("expected a table: {source}");
        };
        let column = table.body[0].columns[0].clone();
        assert_eq!((column.col_span, column.row_span), expected, "{source}");
    }
}

#[test]
fn an_image_takes_its_size_from_attributes_or_style() {
    for (source, sized) in [
        ("<img src=\"a.png\" width=\"100\" height=\"50\">", true),
        ("<img src=\"a.png\" width=\"50%\" height=\"25%\">", true),
        (
            "<img src=\"a.png\" style=\"width: 120px; height: 80px\">",
            true,
        ),
        ("<img src=\"a.png\" width=\"wide\" height=\"2rem\">", false),
    ] {
        let parsed = elements(source);
        let [ParsedHtmlElement::Image(image)] = parsed.as_slice() else {
            panic!("expected an image: {source}");
        };
        assert_eq!(image.dest_url.as_ref(), "a.png");
        assert_eq!(
            (image.width.is_some(), image.height.is_some()),
            (sized, sized),
            "{source}"
        );
    }
    let parsed = elements("<p>Before <img src=\"a.png\" alt=\"A\"> after</p>");
    let [ParsedHtmlElement::Paragraph(paragraph)] = parsed.as_slice() else {
        panic!("expected a paragraph: {parsed:?}");
    };
    assert!(paragraph.contents.iter().any(|chunk| matches!(
        chunk,
        HtmlParagraphChunk::Image(image) if image.alt_text.as_deref() == Some("A")
    )));
}
