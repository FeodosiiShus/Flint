use std::{fs, ops::Range, path::Path, sync::mpsc};

use gpui::TestAppContext;
use imara_diff::sources::lines;
use rand::{Rng as _, SeedableRng as _, rngs::StdRng};
use text::{Buffer, BufferId, ReplicaId};

use super::*;

fn make_diff(
    base: &str,
    buffer_text: &str,
    cx: &mut TestAppContext,
) -> (Buffer, BufferDiffSnapshot) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        buffer_text.to_string(),
    );
    let diff = BufferDiffSnapshot::new_sync(&buffer, base.to_string(), cx);
    (buffer, diff)
}

#[gpui::test]
async fn hunks_cover_the_changed_lines_and_say_how_they_changed(cx: &mut TestAppContext) {
    let added = DiffHunkStatus::added_none();
    let modified = DiffHunkStatus::modified_none();
    let deleted = DiffHunkStatus::deleted_none();
    let cases: &[(&str, &str, &[(Range<u32>, &str, &str, DiffHunkStatus)])] = &[
        ("same\ntext\n", "same\ntext\n", &[]),
        ("", "", &[]),
        ("one\r\ntwo\r\n", "one\ntwo\n", &[]),
        ("", "a\nb\n", &[(0..2, "", "a\nb\n", added)]),
        ("a\nb\n", "", &[(0..0, "a\nb\n", "", deleted)]),
        ("a\nb\n", "\n", &[(0..0, "a\nb", "", deleted)]),
        ("a\n", "\n", &[(0..0, "a", "", deleted)]),
        ("\n", "x\n", &[(0..1, "\n", "x\n", modified)]),
        (
            "one\ntwo",
            "one\ntwo\n",
            &[(1..2, "two", "two\n", modified)],
        ),
        (
            "a\nb\nc\nd\n",
            "a\nB\nc\nNEW\nd\n",
            &[(1..2, "b\n", "B\n", modified), (3..4, "", "NEW\n", added)],
        ),
        (
            "a\nb\nc\nd\ne\n",
            "a\nc\nD\ne\n",
            &[(1..1, "b\n", "", deleted), (2..3, "d\n", "D\n", modified)],
        ),
        (
            "a\nold1\nold2\nc\n",
            "a\nnew\nc\n",
            &[(1..2, "old1\nold2\n", "new\n", modified)],
        ),
    ];

    for (base, buffer_text, expected) in cases {
        let (buffer, diff) = make_diff(base, buffer_text, cx);
        assert_hunks::<&str, _>(diff.hunks(&buffer), &buffer, base, expected);
        assert_eq!(diff.is_empty(), expected.is_empty(), "{buffer_text:?}");
    }

    let (buffer, diff) = make_diff("one\ntwo\n", "one\ntwo", cx);
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].range, Point::new(1, 0)..Point::new(1, 3));
    assert_eq!(hunks[0].status(), modified);

    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new(&buffer, None, None, cx));
    diff.update(cx, |diff, cx| {
        diff.set_base_text(None, buffer.snapshot().clone(), cx)
    })
    .await;
    let created: Vec<_> = diff.update(cx, |diff, cx| {
        diff.snapshot(cx)
            .hunks(&buffer)
            .map(|hunk| hunk.is_created_file())
            .collect()
    });
    assert_eq!(created, [true], "a file without a base is a new one");

    let (buffer, diff) = make_diff("", "a\n", cx);
    assert!(
        diff.hunks(&buffer).all(|hunk| !hunk.is_created_file()),
        "an empty file that got content is not a new one"
    );
}

#[test]
fn a_status_says_how_the_hunk_changed_and_how_far_it_is_staged() {
    use DiffHunkSecondaryStatus as Secondary;
    let cases = [
        (
            DiffHunkStatus::added_none(),
            [true, false, false, false, false],
        ),
        (
            DiffHunkStatus::modified(Secondary::HasSecondaryHunk),
            [false, true, false, true, false],
        ),
        (
            DiffHunkStatus::modified(Secondary::OverlapsWithSecondaryHunk),
            [false, true, false, true, false],
        ),
        (
            DiffHunkStatus::deleted(Secondary::SecondaryHunkAdditionPending),
            [false, false, true, true, true],
        ),
        (
            DiffHunkStatus::deleted(Secondary::SecondaryHunkRemovalPending),
            [false, false, true, false, true],
        ),
    ];

    for (status, expected) in cases {
        let answers = [
            status.is_added(),
            status.is_modified(),
            status.is_deleted(),
            status.has_secondary_hunk(),
            status.is_pending(),
        ];
        assert_eq!(answers, expected, "{status:?}");
    }
}

#[gpui::test]
async fn a_point_keeps_its_line_in_the_base_text_around_changes(cx: &mut TestAppContext) {
    for (base, buffer_text, point, base_point) in [
        (
            "a\nb\nc\n",
            "x\nx\na\nb\nc\n",
            Point::new(3, 1),
            Point::new(1, 1),
        ),
        ("a\nb\nc\n", "a\nc\n", Point::new(1, 1), Point::new(2, 1)),
    ] {
        let (buffer, diff) = make_diff(base, buffer_text, cx);
        assert_eq!(
            diff.buffer_point_to_base_text_point(point, &buffer),
            base_point,
            "{buffer_text:?}"
        );
        assert_eq!(
            diff.base_text_point_to_buffer_point(base_point, &buffer),
            point,
            "{buffer_text:?}"
        );
    }
}

#[test]
fn a_diff_that_only_restores_cannot_stage() {
    assert!(RestoreDiffOperations.supports_restore());
    assert!(!RestoreDiffOperations.supports_staging());
    assert!(!RestoreDiffOperations.supports_unstaging());
}

#[gpui::test]
async fn queries_by_range_return_the_hunks_they_touch(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("a\nb\nc\nd\ne\nf\n", "a\nB\nc\nNEW\nd\ne\nF\n", cx);
    let rows = |first: u32, last: u32| Point::new(first, 0)..Point::new(last, 0);
    let anchors =
        |range: Range<Point>| buffer.anchor_before(range.start)..buffer.anchor_before(range.end);
    let all_backwards = vec![rows(6, 7), rows(3, 4), rows(1, 2)];
    let everything = Anchor::min_max_range_for_buffer(buffer.remote_id());

    for (query, count) in [
        (rows(0, 0), 0),
        (rows(3, 4), 1),
        (rows(1, 4), 2),
        (rows(1, 7), 3),
    ] {
        assert_eq!(
            diff.hunks_intersecting_range(anchors(query.clone()), &buffer)
                .count(),
            count,
            "{query:?}"
        );
    }
    for (query, count) in [(0..12, 3), (3..4, 1), (6..6, 1), (7..9, 0)] {
        assert_eq!(
            diff.hunks_intersecting_base_text_range(query.clone(), &buffer)
                .count(),
            count,
            "base text {query:?}"
        );
    }
    assert_eq!(
        diff.hunks_intersecting_range_rev(everything.clone(), &buffer)
            .map(|hunk| hunk.range)
            .collect::<Vec<_>>(),
        all_backwards
    );
    assert_eq!(
        diff.hunks_intersecting_base_text_range_rev(0..12, &buffer)
            .map(|hunk| hunk.range)
            .collect::<Vec<_>>(),
        all_backwards
    );
    assert_eq!(
        diff.hunks_in_row_range(3..4, &buffer)
            .map(|hunk| hunk.range)
            .collect::<Vec<_>>(),
        vec![rows(3, 4)]
    );

    let (hunk_range, base_range) = diff.range_to_hunk_range(everything, &buffer);
    let hunk_range = hunk_range.map(|range| range.to_point(&buffer));
    assert_eq!((hunk_range, base_range), (Some(rows(1, 7)), Some(2..12)));
    assert_eq!(
        diff.range_to_hunk_range(anchors(rows(0, 0)), &buffer),
        (None, None)
    );
    assert_eq!(
        diff.base_text_range_for_buffer_range(anchors(Point::new(4, 0)..Point::new(4, 1)), &buffer),
        6..7
    );
}

#[gpui::test]
async fn diff_word_diffs_for_single_word_change(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("hello world\n", "hello there\n", cx);
    let hunk = diff.hunks(&buffer).next().expect("hunk");
    assert!(!hunk.base_word_diffs.is_empty());
    assert_eq!(hunk.base_word_diffs.len(), hunk.buffer_word_diffs.len());
    assert!(
        hunk.base_word_diffs
            .iter()
            .any(|range| &"hello world\n"[range.clone()] == "world")
    );
    assert!(
        hunk.buffer_word_diffs
            .iter()
            .any(|range| &buffer.text()[range.to_offset(&buffer)] == "there")
    );
}

#[gpui::test]
async fn hunks_without_a_counterpart_have_no_word_diffs(cx: &mut TestAppContext) {
    let many_base = "b1 one\nb2 two\nb3 three\nb4 four\nb5 five\nb6 six\n";
    let many_changed = "c1 one\nc2 two\nc3 three\nc4 four\nc5 five\nc6 six\n";
    for (base, buffer_text) in [
        ("a\nc\n", "a\nb\nc\n"),
        ("a\nb\nc\n", "a\nc\n"),
        (many_base, many_changed),
    ] {
        let (buffer, diff) = make_diff(base, buffer_text, cx);
        let hunk = diff.hunks(&buffer).next().expect("hunk");
        assert!(hunk.base_word_diffs.is_empty(), "{buffer_text:?}");
        assert!(hunk.buffer_word_diffs.is_empty(), "{buffer_text:?}");
    }
}

#[gpui::test]
async fn marking_all_hunks_pending_shows_what_is_being_staged(cx: &mut TestAppContext) {
    for (stage, buffer_text, status) in [
        (
            true,
            "a\nB!\nc\n",
            DiffHunkSecondaryStatus::SecondaryHunkRemovalPending,
        ),
        (
            false,
            "a\nB\nc\n",
            DiffHunkSecondaryStatus::SecondaryHunkAdditionPending,
        ),
    ] {
        let buffer = Buffer::new(
            ReplicaId::LOCAL,
            BufferId::new(1).unwrap(),
            buffer_text.to_string(),
        );
        let unstaged = cx.new(|cx| BufferDiff::new_with_base_text("a\nB\nc\n", &buffer, cx));
        let uncommitted = cx.new(|cx| {
            let mut diff = BufferDiff::new_with_base_text("a\nb\nc\n", &buffer, cx);
            diff.set_secondary_diff(unstaged);
            diff
        });
        uncommitted.update(cx, |diff, cx| {
            diff.mark_all_hunks_pending(stage, &buffer, cx);
            let hunks: Vec<_> = diff.snapshot(cx).hunks(&buffer).collect();
            assert_eq!(hunks.len(), 1);
            assert_eq!(hunks[0].secondary_status, status);
        });
    }
}

#[gpui::test]
async fn suppressed_hunks_come_back_when_the_pending_ones_are_cleared(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("a\nb\n", &buffer, cx));
    let (sender, receiver) = mpsc::channel();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&diff, move |_, event, _| {
            sender.send(event.clone()).expect("the receiver is alive")
        })
    });
    let shown = |diff: &mut BufferDiff, cx: &mut Context<BufferDiff>| {
        diff.snapshot(cx).hunks(&buffer).count()
    };

    diff.update(cx, |diff, cx| {
        diff.clear_pending_hunks(cx);
        diff.set_pending_hunks(&[], &buffer, cx);
    });
    assert!(
        receiver.try_iter().next().is_none(),
        "nothing changes without pending hunks"
    );

    diff.update(cx, |diff, cx| diff.suppress_all_hunks_pending(&buffer, cx));
    assert_eq!(diff.update(cx, shown), 0);
    receiver.try_iter().for_each(drop);

    diff.update(cx, |diff, cx| diff.clear_pending_hunks(cx));
    assert_eq!(diff.update(cx, shown), 1);
    let events: Vec<_> = receiver.try_iter().collect();
    assert!(
        matches!(
            events.as_slice(),
            [BufferDiffEvent::DiffChanged(change)]
                if change.changed_range.is_some() && change.base_text_changed_range.is_some()
        ),
        "{events:?}"
    );
}

#[gpui::test]
async fn diff_set_pending_hunks_emits_changed_range(cx: &mut TestAppContext) {
    let base = "a\nb\nc\n";
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "a\nB\nc\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text(base, &buffer, cx));
    let hunk = diff.read_with(cx, |diff, cx| {
        diff.snapshot(cx).hunks(&buffer).next().unwrap()
    });
    let pending = PendingHunk::new(
        hunk.buffer_range,
        hunk.diff_base_byte_range,
        buffer.version(),
        PendingSense::Suppress,
    );
    let (tx, rx) = mpsc::channel();
    let subscription =
        cx.update(|cx| cx.subscribe(&diff, move |_, event, _| tx.send(event.clone()).unwrap()));
    diff.update(cx, |diff, cx| {
        diff.set_pending_hunks(&[pending], &buffer, cx)
    });
    drop(subscription);
    let events: Vec<_> = rx.try_iter().collect();
    assert_eq!(events.len(), 1);
    match &events[0] {
        BufferDiffEvent::DiffChanged(change) => {
            let range = change.changed_range.clone().expect("changed range");
            assert_eq!(range.start.to_point(&buffer), Point::new(1, 0));
            assert_eq!(range.end.to_point(&buffer), Point::new(2, 0));
            assert_eq!(change.base_text_changed_range, Some(2..4));
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert_eq!(
        diff.read_with(cx, |diff, cx| diff.snapshot(cx).hunks(&buffer).count()),
        0
    );
}

#[gpui::test]
async fn diff_unstage_staged_hunks_produces_head_replacement(cx: &mut TestAppContext) {
    let buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "head\nTEXT\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text("head\ntext\n", &buffer, cx));
    let hunks: Vec<_> = diff.read_with(cx, |diff, cx| diff.snapshot(cx).hunks(&buffer).collect());
    assert_eq!(hunks.len(), 1);
    let edits = diff.read_with(cx, |diff, _| diff.unstage_staged_hunks(&hunks, &buffer));
    let edits = edits.expect("edits available");
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].0, 5..10);
    assert_eq!(edits[0].1.as_ref(), "text\n");
}

const RANDOM_LINE_POOL: &[&str] = &[
    "",
    "{",
    "}",
    "    foo();",
    "        bar();",
    "\t}",
    "a",
    "a",
    "b",
    "dup",
    "café",
    "😀 line",
];

fn random_line(rng: &mut StdRng) -> &'static str {
    RANDOM_LINE_POOL[rng.random_range(0..RANDOM_LINE_POOL.len())]
}

fn join_lines(lines: &[&str], trailing_newline: bool) -> String {
    let mut text = lines.join("\n");
    if trailing_newline && !text.is_empty() {
        text.push('\n');
    }
    text
}

fn random_text(rng: &mut StdRng) -> String {
    match rng.random_range(0..6) {
        0 => String::new(),
        1 => "\n".repeat(rng.random_range(0..=6)),
        _ => {
            let count = rng.random_range(0..=24);
            let lines: Vec<&str> = (0..count).map(|_| random_line(rng)).collect();
            join_lines(&lines, rng.random_bool(0.75))
        }
    }
}

fn mutate_text(rng: &mut StdRng, text: &str) -> String {
    let trailing_newline = text.ends_with('\n') || text.is_empty();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for _ in 0..rng.random_range(1..=4) {
        match rng.random_range(0..3) {
            0 => {
                let position = if lines.is_empty() {
                    0
                } else {
                    rng.random_range(0..=lines.len())
                };
                lines.insert(position, random_line(rng).to_string());
            }
            1 => {
                if !lines.is_empty() {
                    let position = rng.random_range(0..lines.len());
                    lines.remove(position);
                }
            }
            _ => {
                if !lines.is_empty() {
                    let position = rng.random_range(0..lines.len());
                    lines[position] = random_line(rng).to_string();
                }
            }
        }
    }
    let trailing_newline = if rng.random_bool(0.25) {
        !trailing_newline
    } else {
        trailing_newline
    };
    let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    join_lines(&line_refs, trailing_newline)
}

fn unique_lines_pair(rng: &mut StdRng, id: usize) -> (String, String) {
    let old_count = rng.random_range(0..24);
    let old_lines: Vec<String> = (0..old_count)
        .map(|index| format!("base {id} line {index}"))
        .collect();
    let mut new_lines = old_lines.clone();
    for edit in 0..rng.random_range(1..=4) {
        match rng.random_range(0..3) {
            0 => {
                let position = if new_lines.is_empty() {
                    0
                } else {
                    rng.random_range(0..=new_lines.len())
                };
                new_lines.insert(position, format!("inserted {id} {edit}"));
            }
            1 => {
                if !new_lines.is_empty() {
                    let position = rng.random_range(0..new_lines.len());
                    new_lines.remove(position);
                }
            }
            _ => {
                if !new_lines.is_empty() {
                    let position = rng.random_range(0..new_lines.len());
                    new_lines[position] = format!("changed {id} {edit}");
                }
            }
        }
    }
    if new_lines == old_lines {
        new_lines.push(format!("appended {id}"));
    }
    let trailing_newline = rng.random_bool(0.75);
    let old_refs: Vec<&str> = old_lines.iter().map(String::as_str).collect();
    let new_refs: Vec<&str> = new_lines.iter().map(String::as_str).collect();
    (
        join_lines(&old_refs, trailing_newline),
        join_lines(&new_refs, trailing_newline),
    )
}

fn line_count(text: &str) -> u32 {
    if text.is_empty() {
        0
    } else {
        text.bytes().filter(|&byte| byte == b'\n').count() as u32 + u32::from(!text.ends_with('\n'))
    }
}

fn apply_hunks_to_base(
    hunks: &[DiffHunk],
    buffer: &text::BufferSnapshot,
    base: &str,
) -> (String, u32, u32) {
    let mut result = String::new();
    let mut base_offset = 0;
    let mut added_rows = 0;
    let mut removed_rows = 0;
    for hunk in hunks {
        result.push_str(&base[base_offset..hunk.diff_base_byte_range.start]);
        let added: String = buffer.text_for_range(hunk.range.clone()).collect();
        result.push_str(&added);
        added_rows += line_count(&added);
        removed_rows += line_count(&base[hunk.diff_base_byte_range.clone()]);
        base_offset = hunk.diff_base_byte_range.end;
    }
    result.push_str(&base[base_offset..]);
    (result, added_rows, removed_rows)
}

fn snapshot_line_hunks(
    diff: &BufferDiffSnapshot,
    buffer: &text::BufferSnapshot,
    base: &str,
) -> Vec<(Range<u32>, Range<u32>)> {
    diff.hunks(buffer)
        .map(|hunk| {
            let old_start = base[..hunk.diff_base_byte_range.start]
                .bytes()
                .filter(|&byte| byte == b'\n')
                .count() as u32;
            let old_end = old_start + line_count(&base[hunk.diff_base_byte_range.clone()]);
            let added: String = buffer.text_for_range(hunk.range.clone()).collect();
            let new_start = hunk.range.start.row;
            let new_end = new_start + line_count(&added);
            (old_start..old_end, new_start..new_end)
        })
        .collect()
}

fn apply_line_hunks(old: &str, hunks: &[(Range<u32>, Range<u32>)], expected: &str) -> bool {
    let old_lines: Vec<&str> = lines(old).collect();
    let new_lines: Vec<&str> = lines(expected).collect();
    let mut result = String::new();
    let mut old_position = 0;
    for (old_range, new_range) in hunks {
        let old_start = old_range.start as usize;
        let old_end = old_range.end as usize;
        let new_start = new_range.start as usize;
        let new_end = new_range.end as usize;
        if old_start < old_position
            || old_end < old_start
            || old_end > old_lines.len()
            || new_end < new_start
            || new_end > new_lines.len()
        {
            return false;
        }
        for line in &old_lines[old_position..old_start] {
            result.push_str(line);
        }
        for line in &new_lines[new_start..new_end] {
            result.push_str(line);
        }
        old_position = old_end;
    }
    for line in &old_lines[old_position..] {
        result.push_str(line);
    }
    result == expected
}

#[allow(clippy::disallowed_methods)]
fn run_git(directory: &Path, arguments: &[&str]) -> std::process::Output {
    std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Flint Test")
        .env("GIT_AUTHOR_EMAIL", "test@flint.invalid")
        .env("GIT_COMMITTER_NAME", "Flint Test")
        .env("GIT_COMMITTER_EMAIL", "test@flint.invalid")
        .output()
        .expect("git runs")
}

fn git_ok(directory: &Path, arguments: &[&str]) -> Vec<u8> {
    let output = run_git(directory, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn parse_hunk_part(part: &str) -> (u32, u32) {
    let mut values = part[1..].split(',');
    let start: u32 = values
        .next()
        .expect("start present")
        .parse()
        .expect("valid number");
    let count: u32 = values
        .next()
        .map_or(1, |value| value.parse().expect("valid number"));
    (start, count)
}

fn git_histogram_hunks(cases: &[(String, String)]) -> Vec<Vec<(Range<u32>, Range<u32>)>> {
    let directory = tempfile::tempdir().expect("temporary directory is created");
    let root = directory.path();
    let names: Vec<String> = (0..cases.len())
        .map(|index| format!("case_{index:04}.txt"))
        .collect();
    for (name, (base, _)) in names.iter().zip(cases) {
        fs::write(root.join(name), base.as_bytes()).expect("base text is written");
    }
    git_ok(root, &["init", "-q"]);
    git_ok(root, &["config", "core.autocrlf", "false"]);
    git_ok(root, &["add", "-A"]);
    git_ok(root, &["commit", "-q", "--allow-empty", "-m", "base"]);
    for (name, (_, buffer)) in names.iter().zip(cases) {
        fs::write(root.join(name), buffer.as_bytes()).expect("buffer text is written");
    }
    git_ok(root, &["add", "-A"]);
    git_ok(root, &["commit", "-q", "--allow-empty", "-m", "buffer"]);
    let diff = git_ok(
        root,
        &[
            "diff",
            "-U0",
            "--no-renames",
            "--no-ext-diff",
            "--no-color",
            "--text",
            "--indent-heuristic",
            "--diff-algorithm=histogram",
            "HEAD~1",
            "HEAD",
            "--",
        ],
    );
    let diff = String::from_utf8(diff).expect("git diff output is UTF-8");
    let mut results = vec![Vec::new(); cases.len()];
    let mut current = None;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            current = rest.find(" b/").and_then(|index| {
                rest[..index]
                    .strip_prefix("case_")?
                    .strip_suffix(".txt")?
                    .parse::<usize>()
                    .ok()
            });
        } else if let Some(body) = line.strip_prefix("@@ ") {
            let Some(index) = current else {
                continue;
            };
            let end = body.find(" @@").expect("hunk header closes");
            let mut parts = body[..end].split(' ');
            let old = parse_hunk_part(parts.next().expect("old range present"));
            let new = parse_hunk_part(parts.next().expect("new range present"));
            let old_range = if old.1 == 0 {
                old.0..old.0
            } else {
                (old.0 - 1)..(old.0 - 1 + old.1)
            };
            let new_range = if new.1 == 0 {
                new.0..new.0
            } else {
                (new.0 - 1)..(new.0 - 1 + new.1)
            };
            results[index].push((old_range, new_range));
        }
    }
    results
}

#[gpui::test(iterations = 100)]
async fn diff_property_hunks_apply_and_count_rows(cx: &mut TestAppContext, mut rng: StdRng) {
    let base = random_text(&mut rng);
    let buffer_text = if rng.random_bool(0.65) {
        mutate_text(&mut rng, &base)
    } else {
        random_text(&mut rng)
    };
    let buffer = Buffer::new(ReplicaId::LOCAL, BufferId::new(1).unwrap(), buffer_text);
    let diff = BufferDiffSnapshot::new_sync(&buffer, base.clone(), cx);
    let buffer_text = buffer.text();
    assert_eq!(diff.base_text_string().as_deref(), Some(base.as_str()));
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    let mut result = String::new();
    let mut base_offset = 0;
    let mut previous_base_end = None;
    let mut previous_row_end = None;
    let mut added_rows = 0;
    let mut removed_rows = 0;
    for hunk in &hunks {
        let base_range = hunk.diff_base_byte_range.clone();
        assert!(base_range.start >= base_offset);
        assert!(base_range.end <= base.len());
        if let Some(previous_base_end) = previous_base_end {
            assert!(
                previous_base_end < base_range.start,
                "hunks touch in base: base={base:?} buffer={buffer_text:?}"
            );
        }
        if let Some(previous_row_end) = previous_row_end {
            assert!(
                previous_row_end < hunk.range.start.row,
                "hunks touch in buffer: base={base:?} buffer={buffer_text:?}"
            );
        }
        result.push_str(&base[base_offset..base_range.start]);
        let added: String = buffer.text_for_range(hunk.range.clone()).collect();
        result.push_str(&added);
        let added_count = line_count(&added);
        added_rows += added_count;
        removed_rows += line_count(&base[base_range.clone()]);
        base_offset = base_range.end;
        previous_base_end = Some(base_range.end);
        previous_row_end = Some(hunk.range.start.row + added_count);
    }
    result.push_str(&base[base_offset..]);
    assert_eq!(result, buffer_text, "base={base:?}");
    assert_eq!(
        diff.changed_row_counts(),
        (added_rows, removed_rows),
        "base={base:?} buffer={buffer_text:?}"
    );
}

#[gpui::test]
async fn diff_matches_git_histogram_for_unique_lines(cx: &mut TestAppContext) {
    let mut rng = StdRng::seed_from_u64(0x5eed);
    let mut cases: Vec<(String, String)> =
        (0..40).map(|id| unique_lines_pair(&mut rng, id)).collect();
    for (base, buffer) in [
        ("", ""),
        ("", "a\n"),
        ("a\n", ""),
        ("", "a"),
        ("a", ""),
        ("hello", "world"),
        ("hello\n", "world"),
        ("hello", "world\n"),
        ("a\nb", "a\nB"),
        ("a\n", "a\nb"),
        ("café\n😀\n", "café\n😀!\n"),
        ("one\ntwo\nthree\n", "one\nTWO\nthree\n"),
    ] {
        cases.push((base.to_string(), buffer.to_string()));
    }
    let git_results = git_histogram_hunks(&cases);
    for ((base, buffer_text), git_hunks) in cases.iter().zip(&git_results) {
        let buffer = Buffer::new(
            ReplicaId::LOCAL,
            BufferId::new(1).unwrap(),
            buffer_text.clone(),
        );
        let diff = BufferDiffSnapshot::new_sync(&buffer, base.clone(), cx);
        let hunks: Vec<_> = diff.hunks(&buffer).collect();
        let line_hunks = snapshot_line_hunks(&diff, &buffer, base);
        assert_eq!(
            &line_hunks, git_hunks,
            "base={base:?} buffer={buffer_text:?}"
        );
        let (applied, added_rows, removed_rows) = apply_hunks_to_base(&hunks, &buffer, base);
        assert_eq!(&applied, buffer_text.as_str());
        assert_eq!(diff.changed_row_counts(), (added_rows, removed_rows));
        let git_added: u32 = git_hunks.iter().map(|(_, new)| new.end - new.start).sum();
        let git_removed: u32 = git_hunks.iter().map(|(old, _)| old.end - old.start).sum();
        assert_eq!(diff.changed_row_counts(), (git_added, git_removed));
    }
}

#[gpui::test]
async fn diff_repeated_lines_compare_with_git_histogram(cx: &mut TestAppContext) {
    let mut rng = StdRng::seed_from_u64(0xdeb0);
    let mut cases: Vec<(String, String)> = vec![
        ("\n".to_string(), "\n\n\n\n\n".to_string()),
        ("\n\n\n\n\n".to_string(), "\n".to_string()),
        ("a\n\n{\n}\n".to_string(), "{\n\n\na\n}\n".to_string()),
        ("a\na\n".to_string(), "a\n".to_string()),
        ("dup\ndup\n\n".to_string(), "dup\ndup\n\n\n".to_string()),
        (
            "a\nb\na\na\nb\na\na\n".to_string(),
            "a\nb\nb\na\nb\na\n".to_string(),
        ),
    ];
    while cases.len() < 36 {
        let base = random_text(&mut rng);
        let buffer_text = mutate_text(&mut rng, &base);
        if base != buffer_text {
            cases.push((base, buffer_text));
        }
    }
    let git_results = git_histogram_hunks(&cases);
    for ((base, buffer_text), git_hunks) in cases.iter().zip(&git_results) {
        let buffer = Buffer::new(
            ReplicaId::LOCAL,
            BufferId::new(1).unwrap(),
            buffer_text.clone(),
        );
        let diff = BufferDiffSnapshot::new_sync(&buffer, base.clone(), cx);
        let hunks: Vec<_> = diff.hunks(&buffer).collect();
        let (applied, added_rows, removed_rows) = apply_hunks_to_base(&hunks, &buffer, base);
        assert_eq!(applied, buffer.text());
        assert_eq!(diff.changed_row_counts(), (added_rows, removed_rows));
        assert!(
            apply_line_hunks(base, git_hunks, buffer_text),
            "git hunks invalid: base={base:?} buffer={buffer_text:?}"
        );
        let git_added: u32 = git_hunks.iter().map(|(_, new)| new.end - new.start).sum();
        let git_removed: u32 = git_hunks.iter().map(|(old, _)| old.end - old.start).sum();
        let base_lines = lines(base).count() as i64;
        let buffer_lines = lines(buffer_text).count() as i64;
        assert_eq!(
            base_lines - removed_rows as i64 + added_rows as i64,
            buffer_lines
        );
        assert_eq!(
            base_lines - git_removed as i64 + git_added as i64,
            buffer_lines
        );
        for hunk in &hunks {
            assert!(
                hunk.range.start != hunk.range.end
                    || hunk.diff_base_byte_range.start != hunk.diff_base_byte_range.end
            );
        }
    }
}

fn assert_recalculated_matches_fresh(
    diff: &Entity<BufferDiff>,
    buffer: &Buffer,
    base: &str,
    cx: &mut TestAppContext,
) {
    let snapshot = buffer.snapshot().clone();
    diff.update(cx, |diff, cx| diff.recalculate_diff_sync(&snapshot, cx));
    let updated = diff.read_with(cx, |diff, cx| diff.snapshot(cx));
    let fresh = BufferDiffSnapshot::new_sync(&snapshot, base.to_string(), cx);
    let updated_hunks: Vec<_> = updated
        .hunks(&snapshot)
        .map(|hunk| {
            let status = hunk.status();
            (hunk.range.clone(), hunk.diff_base_byte_range, status)
        })
        .collect();
    let fresh_hunks: Vec<_> = fresh
        .hunks(&snapshot)
        .map(|hunk| {
            let status = hunk.status();
            (hunk.range.clone(), hunk.diff_base_byte_range, status)
        })
        .collect();
    assert_eq!(updated_hunks, fresh_hunks);
    assert_eq!(updated.changed_row_counts(), fresh.changed_row_counts());
    assert_eq!(updated.base_text_string().as_deref(), Some(base));
}

#[gpui::test]
async fn diff_recalculate_after_edits_matches_fresh(cx: &mut TestAppContext) {
    let base = "alpha\nbeta\n\ngamma\n\ndelta\n\n#endif\n";
    let mut buffer = Buffer::new(
        ReplicaId::LOCAL,
        BufferId::new(1).unwrap(),
        "alpha\nBETA\n\ngamma\n\ndelta\n".to_string(),
    );
    let diff = cx.new(|cx| BufferDiff::new_with_base_text(base, &buffer, cx));
    assert_recalculated_matches_fresh(&diff, &buffer, base, cx);

    buffer.edit([(0..0, "header\n")]);
    assert_recalculated_matches_fresh(&diff, &buffer, base, cx);

    let end = buffer.snapshot().len();
    buffer.edit([(end..end, "tail")]);
    assert_recalculated_matches_fresh(&diff, &buffer, base, cx);

    let gamma_offset = buffer.text().find("gamma").unwrap();
    buffer.edit([(gamma_offset..gamma_offset + 5, "GAMMA\n\n")]);
    assert_recalculated_matches_fresh(&diff, &buffer, base, cx);

    let beta_offset = buffer.text().find("BETA").unwrap();
    buffer.edit([(beta_offset..beta_offset + 4, "beta")]);
    assert_recalculated_matches_fresh(&diff, &buffer, base, cx);
}

#[gpui::test]
async fn diff_changed_row_counts_for_unterminated_lines(cx: &mut TestAppContext) {
    assert_eq!(
        make_diff("hello", "world", cx).1.changed_row_counts(),
        (1, 1)
    );
    assert_eq!(make_diff("a\nb", "a\nB", cx).1.changed_row_counts(), (1, 1));
    assert_eq!(
        make_diff("one\ntwo\n", "one\ntwo", cx)
            .1
            .changed_row_counts(),
        (1, 1)
    );
    assert_eq!(
        make_diff("one\ntwo", "one\ntwo\n", cx)
            .1
            .changed_row_counts(),
        (1, 1)
    );
    assert_eq!(make_diff("a\n", "a\nb", cx).1.changed_row_counts(), (1, 0));
    assert_eq!(make_diff("a\nb\n", "\n", cx).1.changed_row_counts(), (0, 2));
    assert_eq!(make_diff("", "a", cx).1.changed_row_counts(), (1, 0));
    assert_eq!(make_diff("a\n", "", cx).1.changed_row_counts(), (0, 1));
    assert_eq!(make_diff("a\nb\n", "a", cx).1.changed_row_counts(), (1, 2));
    assert_eq!(make_diff("", "", cx).1.changed_row_counts(), (0, 0));
}

#[gpui::test]
async fn diff_crlf_base_normalizes_and_counts(cx: &mut TestAppContext) {
    let (buffer, diff) = make_diff("one\r\ntwo\r\nthree\r\n", "one\ntwo\nTHREE\n", cx);
    let hunks: Vec<_> = diff.hunks(&buffer).collect();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].range, Point::new(2, 0)..Point::new(3, 0));
    assert_eq!(
        &"one\ntwo\nthree\n"[hunks[0].diff_base_byte_range.clone()],
        "three\n"
    );
    assert_eq!(diff.changed_row_counts(), (1, 1));
}

fn hunk_rows(part: &str) -> Range<u32> {
    let (start, count) = parse_hunk_part(part);
    if count == 0 {
        start..start
    } else {
        start - 1..start - 1 + count
    }
}

#[gpui::test(iterations = 10)]
async fn diff_staging_and_unstaging_hunks_matches_git_apply(
    cx: &mut TestAppContext,
    mut rng: StdRng,
) {
    let head_text = (0..20)
        .map(|row| format!("line {row}\n"))
        .collect::<String>();
    let buffer_text = (0..20)
        .map(|row| match rng.random_range(0..6) {
            0 => String::new(),
            1 => format!("changed {row}\n"),
            2 => format!("line {row}\nadded after {row}\n"),
            _ => format!("line {row}\n"),
        })
        .collect::<String>();

    let directory = tempfile::tempdir().expect("temporary directory is created");
    let root = directory.path();
    let file = root.join("file.txt");
    git_ok(root, &["init", "-q"]);
    git_ok(root, &["config", "core.autocrlf", "false"]);
    fs::write(&file, &head_text).expect("HEAD text is written");
    git_ok(root, &["add", "-A"]);
    git_ok(root, &["commit", "-q", "-m", "base"]);
    fs::write(&file, &buffer_text).expect("buffer text is written");

    let buffer = Buffer::new(ReplicaId::LOCAL, BufferId::new(1).unwrap(), buffer_text);
    let index_text =
        || String::from_utf8(git_ok(root, &["show", ":file.txt"])).expect("index text is UTF-8");

    for _ in 0..6 {
        let old_index_text = index_text();
        let unstaged = cx.new(|cx| BufferDiff::new_with_base_text(&old_index_text, &buffer, cx));
        let uncommitted = cx.new(|cx| {
            let mut diff = BufferDiff::new_with_base_text(&head_text, &buffer, cx);
            diff.set_secondary_diff(unstaged);
            diff
        });
        let hunks = uncommitted.read_with(cx, |diff, cx| {
            diff.snapshot(cx).hunks(&buffer).collect::<Vec<_>>()
        });
        if hunks.is_empty() {
            return;
        }
        let hunk = hunks[rng.random_range(0..hunks.len())].clone();
        let stage = match hunk.secondary_status {
            DiffHunkSecondaryStatus::HasSecondaryHunk => true,
            DiffHunkSecondaryStatus::NoSecondaryHunk => false,
            status => panic!("a hunk that is staged as a whole has the status {status:?}"),
        };

        let mut diff_arguments = vec!["diff", "-U0", "--no-color", "--diff-algorithm=histogram"];
        let mut apply_arguments = vec!["apply", "--cached", "--unidiff-zero"];
        if !stage {
            diff_arguments.push("--cached");
            apply_arguments.push("--reverse");
        }
        let git_diff =
            String::from_utf8(git_ok(root, &diff_arguments)).expect("git diff output is UTF-8");
        let mut sections = git_diff.split("\n@@ ");
        let file_header = sections.next().expect("the diff has a file header");
        let head_row = |offset: usize| head_text[..offset].matches('\n').count() as u32;
        let git_hunk = sections
            .find(|section| {
                let mut parts = section.split(' ');
                let old_rows = hunk_rows(parts.next().expect("old range present"));
                let new_rows = hunk_rows(parts.next().expect("new range present"));
                if stage {
                    new_rows == (hunk.range.start.row..hunk.range.end.row)
                } else {
                    old_rows
                        == (head_row(hunk.diff_base_byte_range.start)
                            ..head_row(hunk.diff_base_byte_range.end))
                }
            })
            .expect("git shows the same hunk");
        // The header counts the other hunks too, but this one is applied alone, so both of its
        // sides begin at the same row of the index.
        let (ranges, body) = git_hunk.split_once(" @@").expect("hunk header closes");
        let (old_part, new_part) = ranges.split_once(' ').expect("both ranges present");
        let index_row = hunk_rows(if stage { old_part } else { new_part }).start;
        let range_at_index_row = |part: &str| match parse_hunk_part(part).1 {
            0 => format!("{index_row},0"),
            count => format!("{},{count}", index_row + 1),
        };
        let patch = root.join(".git").join("hunk.patch");
        fs::write(
            &patch,
            format!(
                "{file_header}\n@@ -{} +{} @@{}\n",
                range_at_index_row(old_part),
                range_at_index_row(new_part),
                body.trim_end_matches('\n')
            ),
        )
        .expect("patch is written");
        apply_arguments.push(patch.to_str().expect("temporary path is UTF-8"));
        git_ok(root, &apply_arguments);

        let new_index_text = uncommitted
            .update(cx, |diff, cx| {
                diff.stage_or_unstage_hunks(stage, &[hunk], &buffer, true, cx)
            })
            .expect("the file stays in the index");
        assert_eq!(new_index_text.to_string(), index_text());
    }
}

#[gpui::test(iterations = 100)]
async fn diff_restoring_random_hunks_again_changes_nothing(
    cx: &mut TestAppContext,
    mut rng: StdRng,
) {
    let base_text = random_text(&mut rng);
    let buffer_text = mutate_text(&mut rng, &base_text);
    let mut buffer = Buffer::new(ReplicaId::LOCAL, BufferId::new(1).unwrap(), buffer_text);
    let diff = cx.new(|cx| BufferDiff::new_with_base_text(&base_text, &buffer, cx));
    let diff = diff.read_with(cx, |diff, cx| diff.snapshot(cx));
    let hunks = diff.hunks(&buffer).collect::<Vec<_>>();

    let mut expected = buffer.text();
    let mut restored = Vec::new();
    for hunk in hunks.iter().rev() {
        if rng.random_bool(0.6) {
            expected.replace_range(
                hunk.buffer_range.to_offset(&buffer),
                &base_text[hunk.diff_base_byte_range.clone()],
            );
            restored.push(hunk.buffer_range.clone());
        }
    }

    // The diff isn't recalculated in between, so the second time its hunks are outdated.
    for _ in 0..2 {
        let edits = diff.edits_to_restore(restored.clone(), &buffer);
        buffer.edit(edits);
        assert_eq!(buffer.text(), expected);
    }

    let all_hunks = hunks.iter().map(|hunk| hunk.buffer_range.clone());
    let edits = diff.edits_to_restore(all_hunks, &buffer);
    buffer.edit(edits);
    assert_eq!(buffer.text(), base_text);
}
