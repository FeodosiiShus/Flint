use super::*;
use gpui::App;
use language::Buffer;

#[gpui::test]
fn test_is_inside_word_between_stacked_marks(cx: &mut App) {
    let buffer = cx.new(|cx| Buffer::local("e\u{301}\u{301}x\n", cx));
    let multibuffer = cx.new(|cx| MultiBuffer::singleton(buffer.clone(), cx));
    let snapshot = multibuffer.read(cx).snapshot(cx);
    // Between the two stacked marks (and around them) the neighbours
    // belong to the same word grapheme: e + U+0301 + U+0301 + x.
    let mark1 = "e".len();
    let mark2 = mark1 + "\u{301}".len();
    assert!(
        snapshot.is_inside_word(MultiBufferOffset(mark1), None),
        "on first mark"
    );
    assert!(
        snapshot.is_inside_word(MultiBufferOffset(mark2), None),
        "between stacked marks"
    );
    assert!(
        snapshot.is_inside_word(MultiBufferOffset(mark2 + "\u{301}".len()), None),
        "on x side"
    );
    assert!(
        !snapshot.is_inside_word(MultiBufferOffset::ZERO, None),
        "start of text"
    );
}
