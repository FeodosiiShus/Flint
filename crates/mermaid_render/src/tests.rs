use std::sync::Arc;

use gpui::{SvgRenderer, rgb};

use super::*;

fn renderer() -> SvgRenderer {
    SvgRenderer::new(Arc::new(assets::Assets))
}

fn theme() -> MermaidTheme {
    MermaidTheme {
        dark_mode: false,
        font_family: "IBM Plex Sans".into(),
        font_size: 15.,
        background: rgb(0xffffff).into(),
        surface: rgb(0xf8fafc).into(),
        container: rgb(0xf1f5f9).into(),
        border: rgb(0x94a3b8).into(),
        text: rgb(0x0f172a).into(),
        warning: rgb(0xb45309).into(),
        error: rgb(0xdc2626).into(),
        accents: [rgb(0x2563eb).into(); 8],
    }
}

#[test]
fn every_common_diagram_is_drawn_with_its_labels() {
    let diagrams = [
        ("flowchart LR\n A[Start] --> B[Кінець]", ["Start", "Кінець"]),
        (
            "sequenceDiagram\n Alice->>Богдан: Привіт",
            ["Alice", "Привіт"],
        ),
        (
            "classDiagram\n class Притулок {\n +name() String\n }",
            ["Притулок", "name"],
        ),
        (
            "stateDiagram-v2\n [*] --> Waiting\n Waiting --> Готово",
            ["Waiting", "Готово"],
        ),
        (
            "erDiagram\n CUSTOMER ||--o{ ЗАМОВЛЕННЯ : places",
            ["CUSTOMER", "ЗАМОВЛЕННЯ"],
        ),
        (
            "gantt\n title Plan\n dateFormat YYYY-MM-DD\n section Робота\n Draft :2026-01-01, 3d",
            ["Plan", "Робота"],
        ),
        (
            "pie title Pets\n \"Dogs\" : 3\n \"Коти\" : 2",
            ["Pets", "Коти"],
        ),
        ("mindmap\n root((Project))\n  Тести", ["Project", "Тести"]),
        (
            "gitGraph\n commit id: \"first\"\n branch \"гілка\"\n commit id: \"другий\"",
            ["first", "другий"],
        ),
    ];
    let renderer = renderer();
    for (source, labels) in diagrams {
        let svg = render_to_svg(source, &theme(), &renderer).expect(source);
        renderer.parse_svg(svg.as_bytes()).expect(source);
        for label in labels {
            assert!(svg.contains(label), "{label} is missing in {source}");
        }
    }
}

#[test]
fn hostile_and_broken_sources_end_in_an_error_or_a_drawing() {
    let nested = format!(
        "flowchart TD\n{}{}",
        "subgraph a\n".repeat(2_000),
        "end\n".repeat(2_000)
    );
    let many_edges = format!("flowchart TD\n{}", "A-->B\nB-->A\n".repeat(2_000));
    let sources = [
        "",
        "nonsense",
        "flowchart TD\n A[",
        "flowchart TD\n subgraph A\n B\n end\n subgraph B\n A\n end",
        "erDiagram\n顧客 {\n 文字列 名前\n}",
        "pie\n \"a\" : 1e309\n \"b\" : -1",
        "gantt\n dateFormat YYYY\n A :a, 0001, 99999999d",
        nested.as_str(),
        many_edges.as_str(),
    ];
    let renderer = renderer();
    for source in sources {
        let _result = render_to_svg(source, &theme(), &renderer);
    }
    let too_long = format!("flowchart TD\n A[{}]", "a".repeat(40_000));
    assert!(matches!(
        render_to_svg(&too_long, &theme(), &renderer),
        Err(RenderError::TooLong)
    ));
}

#[test]
fn a_directive_cannot_restyle_a_diagram() {
    let source = "%%{init: {\"themeCSS\": \".node rect { fill: #abcdef; }\", \"themeVariables\": {\"primaryColor\": \"#abcdef\"}}}%%\nflowchart LR\n A --> B";
    let svg = render_to_svg(source, &theme(), &renderer()).expect("the diagram is drawn");
    assert!(!svg.contains("#abcdef"), "{svg}");
}

#[test]
fn the_large_picture_has_the_background_and_the_scale() {
    let svg = on_background("<svg></svg>", 100., 50., 2., rgb(0x102030).into());
    let tree = renderer().parse_svg(svg.as_bytes()).expect("it is an SVG");
    assert_eq!(tree.size(), gpui::size(200., 100.));
    assert!(svg.contains("#102030"));
}

#[test]
fn a_diagram_has_no_background_of_its_own() {
    let theme = MermaidTheme {
        background: rgb(0x123456).into(),
        ..theme()
    };
    let renderer = renderer();
    let svg = render_to_svg("flowchart LR\n A", &theme, &renderer).expect("the diagram is drawn");
    let tree = renderer.parse_svg(svg.as_bytes()).expect("it is an SVG");
    let picture = renderer.render_parsed(&tree, 1.).expect("it is drawn");
    let corner = picture.as_bytes(0).map(|pixels| pixels[3]);
    assert_eq!(corner, Some(0), "{svg}");
}

#[test]
fn nodes_are_not_colored_by_their_order_and_an_authors_color_stays() {
    let renderer = renderer();
    let drawn = |source: &str, accent: u32| {
        let theme = MermaidTheme {
            accents: [rgb(accent).into(); 8],
            ..theme()
        };
        let svg = render_to_svg(source, &theme, &renderer).expect(source);
        // Every drawing has an id of its own.
        let id = svg
            .split_once("id=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(id, _)| id.to_string())
            .expect("the SVG has an id");
        svg.replace(&id, "diagram")
    };
    // Without the style sheet, which also tints tooltips and composite states with the accent.
    let elements = |svg: &str| match (svg.find("<style>"), svg.find("</style>")) {
        (Some(start), Some(end)) => format!("{}{}", &svg[..start], &svg[end..]),
        _ => svg.to_string(),
    };
    for source in [
        "flowchart LR\n A[Start] --> B[End]",
        "stateDiagram-v2\n [*] --> Waiting\n Waiting --> Done",
    ] {
        let orange = drawn(source, 0xff8800);
        let green = drawn(source, 0x00aa44);
        assert_eq!(elements(&orange), elements(&green), "{source}");
    }
    assert!(drawn("flowchart LR\n A --> B\n style A fill:#ff0000", 0).contains("#ff0000"));
}
