//! Cases of git output and log filters that no test against a real repository reaches.

use std::path::{Path, PathBuf};

use anyhow::anyhow;
use gpui::SharedString;

use super::*;

const SHA_A: &str = "1111111111111111111111111111111111111111";
const SHA_B: &str = "2222222222222222222222222222222222222222";

fn path(path: &str) -> RepoPath {
    RepoPath::new(path).unwrap()
}

fn shared(text: &str) -> SharedString {
    SharedString::from(text.to_string())
}

#[test]
fn a_commit_object_gives_parents_identities_and_message() {
    let content = format!(
        "tree abc\nparent not-an-oid\nparent {SHA_A}\nparent {SHA_B}\n\
         author Mary Jane <mj@example.com> -100 +0000\n\
         committer Bob <bob@example.com> 200 +0100\n\
         encoding UTF-8\n\
         \n Subject \n\nBody"
    );
    let commit = parse_cat_file_commit(SHA_A.parse().unwrap(), &content).unwrap();
    assert_eq!(
        commit.parents.as_slice(),
        [SHA_A.parse::<Oid>().unwrap(), SHA_B.parse().unwrap()]
    );
    assert_eq!(commit.author_name.as_ref(), "Mary Jane");
    assert_eq!(commit.author_email.as_ref(), "mj@example.com");
    assert_eq!(commit.author_timestamp, -100);
    assert_eq!(commit.commit_timestamp, -100);
    assert_eq!(commit.committer_name.as_ref(), "Bob");
    assert_eq!(commit.committer_timestamp, 200);
    assert_eq!(commit.subject.as_ref(), " Subject ");
    assert_eq!(commit.message.as_ref(), " Subject \n\nBody");

    let broken = parse_cat_file_commit(
        SHA_A.parse().unwrap(),
        "author NoEmail 10 +0000\ncommitter C <c@x> soon +0000",
    )
    .unwrap();
    assert_eq!(broken.author_name.as_ref(), "");
    assert_eq!(broken.author_timestamp, 10);
    assert_eq!(broken.committer_timestamp, 0);
    assert_eq!(broken.message.as_ref(), "");
}

#[test]
fn branch_and_upstream_names_come_from_their_full_refs() {
    for (ref_name, name, remote) in [
        ("refs/heads/feature/a", "feature/a", None),
        (
            "refs/remotes/origin/feature/a",
            "origin/feature/a",
            Some("origin"),
        ),
        ("refs/tags/v1", "refs/tags/v1", None),
        ("origin/main", "origin/main", None),
    ] {
        let branch = Branch {
            slashed_remote: None,
            is_head: false,
            ref_name: shared(ref_name),
            upstream: None,
            most_recent_commit: None,
        };
        assert_eq!(branch.name(), name, "{ref_name}");
        assert_eq!(branch.is_remote(), remote.is_some(), "{ref_name}");
        assert_eq!(branch.remote_name(), remote, "{ref_name}");

        let upstream = Upstream {
            slashed_remote: None,
            ref_name: shared(ref_name),
            tracking: UpstreamTracking::Gone,
        };
        assert_eq!(upstream.remote_name(), remote, "{ref_name}");
        assert_eq!(
            upstream.stripped_ref_name(),
            remote.map(|_| name),
            "{ref_name}"
        );
    }
}

#[test]
fn worktrees_are_named_after_their_branch_and_folder() {
    let worktree = |path: &str, ref_name: Option<&str>, is_main| Worktree {
        path: PathBuf::from(path),
        ref_name: ref_name.map(shared),
        sha: shared("abcdef1234567"),
        is_main,
        is_bare: false,
    };
    assert_eq!(worktree("/a", None, false).display_name(), "abcdef1");

    let linked = worktree("/a/b/feature", Some("refs/heads/topic"), false);
    assert_eq!(linked.display_name(), "topic");
    assert_eq!(linked.directory_name(None), "feature");
    assert_eq!(
        linked.directory_name(Some(Path::new("/x/other"))),
        "feature"
    );
    // A folder named like the open one is told apart by its parent.
    assert_eq!(linked.directory_name(Some(Path::new("/x/feature"))), "b");

    let main = worktree("/repo", Some("refs/heads/main"), true);
    assert_eq!(main.directory_name(None), "main worktree");
}

#[test]
fn records_without_a_path_or_head_are_no_worktrees() {
    let worktrees = parse_worktrees(
        b"worktree /a\0branch refs/heads/main\0\0HEAD aa\0\0worktree /ok\0HEAD bb\0",
        None,
    );
    let paths = worktrees
        .iter()
        .map(|worktree| worktree.path.as_path())
        .collect::<Vec<_>>();
    assert_eq!(paths, [Path::new("/ok")]);
}

#[test]
fn branch_listing_reads_tracking_and_skips_broken_lines() {
    let line = |name: &str, tracking: &str, date: &str| {
        format!(
            "*\0{SHA_A}\0\0refs/heads/{name}\0refs/remotes/origin/{name}\0{tracking}\0{date}\0A\0s"
        )
    };
    let input = [
        line("ahead", "[ahead 3]", "1"),
        line("behind", "[behind 2]", "1"),
        line("both", "[behind 2, ahead 3]", "1"),
        line("gone", "[gone]", "1"),
        line("even", "", "1"),
        line("no-bracket", "ahead 1", "1"),
        line("no-number", "[ahead x]", "1"),
        line("no-date", "", "soon"),
    ]
    .join("\n");
    let tracking = parse_branch_input(&input)
        .unwrap()
        .iter()
        .map(|branch| {
            (
                branch.name().to_string(),
                branch.tracking_status(),
                branch
                    .upstream
                    .as_ref()
                    .is_some_and(|u| u.tracking.is_gone()),
            )
        })
        .collect::<Vec<_>>();
    let tracked = |name: &str, ahead, behind| {
        let status = UpstreamTrackingStatus { ahead, behind };
        (name.to_string(), Some(status), false)
    };
    assert_eq!(
        tracking,
        [
            tracked("ahead", 3, 0),
            tracked("behind", 0, 2),
            tracked("both", 3, 2),
            ("gone".to_string(), None, true),
            tracked("even", 0, 0),
        ]
    );
}

#[test]
fn containing_branches_leave_out_remote_heads_and_tags() {
    let branches = parse_containing_branches(
        "refs/remotes/origin/HEAD\nrefs/remotes/origin/main\nrefs/tags/v1\nrefs/heads/a/b\n",
    );
    assert_eq!(branches, [shared("a/b"), shared("origin/main")]);
}

#[test]
fn file_history_lists_each_file_once_and_skips_commits_without_files() {
    let histories = parse_file_history_changed_files_output(
        "one\x1etwo\0\n\nb\0a\0\0a\0",
        &[path("a"), path("c")],
        &Default::default(),
    );
    assert_eq!(histories[0].file_sets, [vec![path("a"), path("b")]]);
    assert!(histories[1].file_sets.is_empty());
}

#[test]
fn graph_lines_that_git_would_not_print_are_tolerated() {
    let parents = format!("{SHA_A}\0zz {SHA_B}\0replaced, tag: v1\0soon");
    let commits = parse_initial_graph_output(
        ["", "not-an-oid\0\0\x0010", SHA_A, parents.as_str()].into_iter(),
    );
    assert_eq!(commits.len(), 1);
    assert_eq!(
        commits[0].parents.as_slice(),
        [SHA_B.parse::<Oid>().unwrap()]
    );
    assert_eq!(commits[0].ref_names, [shared("tag: v1")]);
    assert_eq!(commits[0].committer_timestamp, 0);
}

#[test]
fn conflicted_paths_are_grouped_by_the_sides_that_exist() {
    let groups = conflict_checkout_groups(
        "junk\x00100644 a 2\tz\x00100644 a 2\ta\x00100644 a 3\ttheirs\x00\
         100644 a 2\tboth\x00100644 a 3\tboth\x00100644 a 1\tbase\x00",
    );
    let owned = |paths: &[&str]| {
        paths
            .iter()
            .map(|path| path.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        groups,
        [
            ("-m", owned(&["both"])),
            ("--ours", owned(&["a", "z"])),
            ("--theirs", owned(&["theirs"])),
        ]
    );
}

#[test]
fn the_sequencer_operation_is_named_by_its_first_command() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(sequencer_operation(dir.path()), None);
    std::fs::create_dir(dir.path().join("sequencer")).unwrap();
    for (todo, expected) in [
        (
            "pick abc one\nrevert def two\n",
            Some(RepositoryOperation::CherryPick),
        ),
        (
            "\n# a comment\nrevert abc one\n",
            Some(RepositoryOperation::Revert),
        ),
        ("# only a comment\n", None),
        ("exec true\n", None),
    ] {
        std::fs::write(dir.path().join("sequencer/todo"), todo).unwrap();
        assert_eq!(sequencer_operation(dir.path()), expected, "{todo:?}");
    }
}

#[test]
fn untracked_files_are_reported_first_and_known_failures_are_kept() {
    let stderr = "error: Your local changes to the following files would be overwritten by \
                  checkout:\n\tlocal\nerror: The following untracked working tree files would \
                  be overwritten by checkout:\n\tnew";
    assert_eq!(
        classify_git_failure(stderr),
        GitFailureKind::UntrackedFilesWouldBeOverwritten {
            files: vec!["new".to_string()]
        }
    );
    assert_eq!(
        classify_git_failure("fatal: 'a' is already checked out at '/unterminated"),
        GitFailureKind::Other
    );

    let known = GitFailure {
        kind: GitFailureKind::UnmergedFiles,
        message: "fatal: bad revision 'x'".to_string(),
    };
    for (error, kind) in [
        (anyhow::Error::new(known), GitFailureKind::UnmergedFiles),
        (
            anyhow!("fatal: bad revision 'x'"),
            GitFailureKind::RevisionNotFound,
        ),
    ] {
        let failure = into_git_failure(error);
        assert_eq!(
            failure.downcast_ref::<GitFailure>().map(|f| &f.kind),
            Some(&kind)
        );
    }
}

#[test]
fn pathspecs_that_fill_the_limit_exactly_stay_in_one_chunk() {
    let long = path(&"a".repeat(MAX_PATHSPEC_ARGUMENT_BYTES - 3));
    assert_eq!(chunk_pathspecs(&[long, path("b")]).len(), 1);
}

#[test]
fn status_of_the_repository_root_is_asked_for_with_a_dot() {
    let arguments = git_status_args(&[path("")]);
    assert_eq!(arguments.last().map(|a| a.as_os_str()), Some(".".as_ref()));
}

#[test]
fn an_author_without_a_name_or_email_is_shown_by_the_other() {
    for (name, email, identity) in [
        ("Ann", "a@x", "Ann <a@x>"),
        ("", "a@x", "a@x"),
        ("Ann", "", "Ann"),
    ] {
        let user = GitUser {
            name: shared(name),
            email: shared(email),
        };
        assert_eq!(user.identity(), identity);
    }
}

#[test]
fn fetch_options_survive_the_trip_to_a_remote_project() {
    let origin = FetchOptions::Remote(Remote {
        name: shared("origin"),
    });
    for (options, remote, unshallow, argument) in [
        (FetchOptions::All, None, false, "--all"),
        (FetchOptions::Unshallow, None, true, "--unshallow"),
        (origin, Some("origin"), false, "origin"),
    ] {
        let remote = remote.map(str::to_string);
        assert_eq!(options.to_proto(), remote);
        assert_eq!(FetchOptions::from_proto(remote, unshallow, None), options);
        assert_eq!(options.to_string(), argument);
    }
}

fn text_filter(pattern: &str, regex: bool, match_case: bool) -> LogTextFilter {
    LogTextFilter {
        pattern: shared(pattern),
        regex,
        match_case,
    }
}

#[test]
fn every_match_of_the_searched_text_is_found() {
    for (pattern, regex, match_case, message, ranges) in [
        ("", false, false, "abc", vec![]),
        ("ab", false, true, "ABab-ab", vec![2..4, 5..7]),
        ("abc", false, false, "abcABC", vec![0..3, 3..6]),
        ("é", false, false, "xéÉ", vec![1..3, 3..5]),
        ("[0-9]+", true, false, "a12b345", vec![1..3, 4..7]),
        ("a*", true, false, "bbb", vec![]),
        ("(", true, true, "a(", vec![1..2]),
    ] {
        let filter = text_filter(pattern, regex, match_case);
        assert_eq!(
            filter.matching_ranges(message),
            ranges,
            "{pattern:?} in {message:?}"
        );
        if !ranges.is_empty() {
            assert!(filter.matches(message), "{pattern:?} in {message:?}");
        }
    }
    assert!(!text_filter("Fix [0-9]", true, true).matches("fix 1"));
}

#[test]
fn a_commit_is_kept_when_its_author_and_date_match() {
    let alice = |match_case: bool| LogFilter {
        authors: vec![shared("Bob <b@x>"), shared("alice <A@X>")],
        text: match_case.then(|| text_filter("fix", false, true)),
        ..Default::default()
    };
    assert!(alice(false).author_matches("Alice", "a@x"));
    assert!(!alice(true).author_matches("Alice", "a@x"));
    assert!(!alice(false).author_matches("Alice", ""));
    assert!(LogFilter::default().author_matches("Alice", "a@x"));

    let range = LogFilter {
        after: Some(10),
        before: Some(20),
        ..Default::default()
    };
    for (timestamp, kept) in [(9, false), (10, true), (20, true), (21, false)] {
        assert_eq!(range.date_matches(timestamp), kept, "{timestamp}");
    }
}

#[test]
fn a_filter_without_conditions_or_usable_revisions_is_recognised() {
    let mut filter = LogFilter {
        text: Some(text_filter(" ", false, false)),
        ..Default::default()
    };
    assert!(filter.text_filter().is_none());
    assert!(!filter.has_commit_conditions());
    assert!(!filter.matches_nothing());

    for condition in [
        LogFilter {
            authors: vec![shared("A")],
            ..Default::default()
        },
        LogFilter {
            after: Some(1),
            ..Default::default()
        },
        LogFilter {
            before: Some(1),
            ..Default::default()
        },
        LogFilter {
            text: Some(text_filter("x", false, false)),
            ..Default::default()
        },
    ] {
        assert!(condition.has_commit_conditions());
    }

    filter.revisions = vec![shared("-bad"), shared("")];
    assert!(filter.matches_nothing());
}

#[test]
fn short_and_multibyte_shas_are_shown_whole_when_they_cannot_be_cut() {
    let mut worktree = Worktree {
        path: PathBuf::from("/a"),
        ref_name: None,
        sha: shared("abc"),
        is_main: false,
        is_bare: false,
    };
    assert_eq!(worktree.display_name(), "abc");
    worktree.sha = shared("привет");
    assert_eq!(worktree.display_name(), "привет");
    worktree.sha = shared("😀😀😀");
    assert_eq!(worktree.display_name(), "😀😀😀");

    let mut details = CommitDetails {
        sha: shared("abc"),
        ..Default::default()
    };
    assert_eq!(details.short_sha(), "abc");
    details.sha = shared("привет");
    assert_eq!(details.short_sha(), "привет");
    details.sha = shared("abcdef1234567");
    assert_eq!(details.short_sha(), "abcdef1");
}

#[test]
fn binary_detection_reads_only_the_first_bytes() {
    assert!(!is_binary_content(b"plain text"));
    assert!(!is_binary_content(&[]));
    let mut long = vec![b'a'; 8000];
    assert!(!is_binary_content(&long));
    long.push(0);
    assert!(!is_binary_content(&long));
    let mut inside = vec![b'a'; 7999];
    inside.extend_from_slice(b"\0\xf0\x9f\x98\x80");
    assert!(is_binary_content(&inside));
}

#[test]
fn case_insensitive_search_finds_multibyte_text() {
    for (pattern, message, ranges) in [
        ("ПРИВЕТ", "скажи привет 😀", vec![11..23]),
        ("😀", "a😀b😀", vec![1..5, 6..10]),
        ("ré", "Réunion", vec![0..3]),
    ] {
        let filter = text_filter(pattern, false, false);
        assert_eq!(
            filter.matching_ranges(message),
            ranges,
            "{pattern:?} in {message:?}"
        );
    }
}

#[test]
fn cat_file_headers_with_missing_or_wrong_fields_are_errors() {
    let sha = SHA_A.parse::<Oid>().unwrap();
    let commit =
        format!("tree abc\nauthor A <a@x> 1 +0000\ncommitter C <c@x> 2 +0000\n\nПривет 😀\n");
    let good = format!("{SHA_A} commit {}\n{commit}\n", commit.len());
    let parsed = smol::block_on(read_single_commit_response(
        &mut smol::io::Cursor::new(good.into_bytes()),
        &sha,
    ))
    .unwrap();
    assert_eq!(parsed.subject.as_ref(), "Привет 😀");

    for header in [
        "\n",
        "only-one-field\n",
        "abc blob 3\nabc\n",
        "abc commit not-a-size\n",
        "abc missing\n",
    ] {
        let result = smol::block_on(read_single_commit_response(
            &mut smol::io::Cursor::new(header.as_bytes().to_vec()),
            &sha,
        ));
        assert!(result.is_err(), "{header:?}");
    }
}

#[test]
fn regex_search_and_backslashes_in_authors_reach_git_as_such() {
    let regex = LogFilter {
        text: Some(text_filter("fix.*", true, false)),
        ..Default::default()
    };
    assert_eq!(
        regex.condition_args(),
        ["--grep=fix.*", "--extended-regexp", "--regexp-ignore-case"]
    );
    let fixed = LogFilter {
        authors: vec![shared("A\\B")],
        text: Some(text_filter("fix", false, true)),
        ..Default::default()
    };
    assert_eq!(
        fixed.condition_args(),
        [
            "--grep=fix",
            "--fixed-strings",
            "--author=A\\\\B",
            "--no-use-mailmap"
        ]
    );
}
