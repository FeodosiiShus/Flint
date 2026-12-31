use super::*;
use crate::{LanguageConfig, buffer_tests::typescript_lang};
use gpui::App;
use std::sync::Arc;
use text::{Buffer, BufferId, ReplicaId};

#[gpui::test]
fn test_layers_for_range_with_many_injected_layers(cx: &mut App) {
    // TypeScript injects a "comment" layer for every comment, so a file
    // with a comment per line has one layer per line. With pruning working,
    // a query over a few lines returns exactly the layers overlapping that
    // range; before the min_depth fix every lookup visited all of them.
    let registry = Arc::new(LanguageRegistry::test(cx.background_executor().clone()));
    let typescript = typescript_lang();
    let comment = Arc::new(
        Language::new(
            LanguageConfig {
                name: "Comment".into(),
                hidden: true,
                ..LanguageConfig::default()
            },
            Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        )
        .with_highlights_query("")
        .unwrap(),
    );
    registry.add(typescript.clone());
    registry.add(comment);

    let line_count = 200;
    let text = (0..line_count)
        .map(|index| format!("export const value{index} = {index}; // заметка {index} 🦀"))
        .collect::<Vec<_>>()
        .join("\n");
    let buffer = Buffer::new(ReplicaId::LOCAL, BufferId::new(1).unwrap(), text);

    let mut syntax_map = SyntaxMap::new(&buffer);
    syntax_map.set_language_registry(registry);
    syntax_map.reparse(typescript, &buffer);

    let all_layers = syntax_map
        .layers_for_range(0..buffer.len(), &buffer, true)
        .collect::<Vec<_>>();
    assert!(
        all_layers.len() > line_count,
        "expected a root layer plus one comment layer per line, got {}",
        all_layers.len()
    );

    // A range over three lines in the middle: root layer plus the comment
    // layer of each of those lines only. Offsets come from newline positions
    // in the text itself, which are byte offsets even with multi-byte
    // characters on each line.
    let full_text = buffer.as_rope().to_string();
    let newline_after = |newline_index: usize| {
        full_text
            .match_indices('\n')
            .nth(newline_index)
            .map(|(index, _)| index)
    };
    let start = newline_after(99).map_or(0, |index| index + 1);
    let end = newline_after(102).unwrap_or(buffer.len());
    LAYER_RANGE_SUMMARY_VISITS.set(0);
    let layers = syntax_map
        .layers_for_range(start..end, &buffer, true)
        .collect::<Vec<_>>();
    let visits = LAYER_RANGE_SUMMARY_VISITS.get();
    assert!(
        visits < all_layers.len() / 2,
        "expected pruning to skip most summaries, visited {visits} of {} layers",
        all_layers.len()
    );
    assert_eq!(layers.len(), 4, "root layer plus three comment layers");
    assert_eq!(layers[0].depth, 0);
    assert!(layers[1..].iter().all(|layer| layer.depth == 1));
    let comment_text = layers[1..]
        .iter()
        .map(|layer| {
            full_text
                .get(layer.node().byte_range())
                .unwrap_or_default()
                .to_string()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        comment_text,
        [
            "// заметка 100 🦀",
            "// заметка 101 🦀",
            "// заметка 102 🦀"
        ],
        "only the comment layers of the queried lines"
    );

    // A point query inside the last line's comment returns its comment
    // layer as the deepest.
    let last_line_start = newline_after(line_count - 2).map_or(0, |index| index + 1);
    let last_offset = full_text[last_line_start..]
        .find("//")
        .map_or(last_line_start, |index| last_line_start + index + 1);
    let point_layers = syntax_map
        .layers_for_range(last_offset..last_offset, &buffer, true)
        .collect::<Vec<_>>();
    assert_eq!(
        point_layers.len(),
        2,
        "root layer plus last line's comment layer"
    );
    assert_eq!(point_layers.last().map(|layer| layer.depth), Some(1));
}
