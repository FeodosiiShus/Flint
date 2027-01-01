use super::frames::{Frame, Recording};

/// The rows of the transcript that are there but show nothing. The last row says what the agent
/// does, and may have nothing to say.
fn empty_rows(frame: &Frame) -> Vec<String> {
    let prefix = "timeline-row-content-";
    let index = |name: &str| name.strip_prefix(prefix)?.parse::<usize>().ok();
    let last = frame.names().filter_map(index).max();
    frame
        .names()
        .filter(|name| index(name).is_some_and(|index| Some(index) != last))
        .filter(|name| frame.text_in(name).is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[track_caller]
pub(super) fn assert_no_empty_rows(recording: &Recording, input: &str) {
    for (index, frame) in recording.0.iter().enumerate() {
        let empty = empty_rows(frame);
        assert!(
            empty.is_empty(),
            "{input}: {empty:?} are empty in frame {index} of {}",
            recording.0.len()
        );
    }
}

/// Whether each frame, from the first one that does, shows `text` in the element `name`.
#[track_caller]
pub(super) fn assert_stays(recording: &Recording, name: &str, text: &str) {
    let shown = recording
        .0
        .iter()
        .map(|frame| frame.text_in(name).contains(text))
        .collect::<Vec<_>>();
    let first = shown.iter().position(|shown| *shown);
    assert!(
        first.is_some_and(|first| shown.iter().skip(first).all(|shown| *shown)),
        "{name} shows {text:?} in these frames: {shown:?}"
    );
}
