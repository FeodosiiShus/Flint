use super::*;

fn texts(before: &str, saved: &str) -> Texts {
    Texts {
        before: before.to_string(),
        saved: saved.to_string(),
    }
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds)
}

fn saved_texts(history: &History, path: &str) -> Vec<String> {
    let versions = history.versions(Path::new(path)).expect("the versions");
    versions
        .iter()
        .map(|version| version.texts().expect("the texts").saved)
        .collect()
}

fn history(directory: &tempfile::TempDir, size_limit: u64) -> History {
    History::new(directory.path().join("history"), size_limit)
}

#[test]
fn saves_within_ten_seconds_are_one_version_that_has_the_last_of_them() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    for (second, saved) in [(0, "a"), (4, "ab"), (9, "abc"), (10, "abcd")] {
        history
            .record(Path::new("/file"), &texts("", saved), at(second))
            .expect("recorded");
    }

    assert_eq!(saved_texts(&history, "/file"), ["abc", "abcd"]);
}

#[test]
fn a_save_after_another_read_of_the_file_is_a_version_of_its_own() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    let path = Path::new("/file");
    history
        .record(path, &texts("", "mine"), at(0))
        .expect("recorded");
    history
        .record(path, &texts("theirs", "theirs mine"), at(1))
        .expect("recorded");

    assert_eq!(saved_texts(&history, "/file"), ["mine", "theirs mine"]);
}

#[test]
fn old_versions_go_and_an_overwritten_one_too() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    history
        .record(Path::new("/lost"), &texts("", "lost"), at(0))
        .expect("recorded");
    history.versions(Path::new("/lost")).expect("the versions")[0]
        .mark_overwritten()
        .expect("marked");
    history
        .record(Path::new("/old"), &texts("", "old"), at(0))
        .expect("recorded");

    let much_later = at(RETENTION.as_secs() + 1);
    history
        .record(Path::new("/new"), &texts("", "new"), much_later)
        .expect("recorded");

    assert!(saved_texts(&history, "/lost").is_empty());
    assert!(saved_texts(&history, "/old").is_empty());
    assert_eq!(saved_texts(&history, "/new"), ["new"]);
}

#[test]
fn over_the_limit_the_oldest_goes_and_an_overwritten_one_stays() {
    let directory = tempfile::tempdir().expect("a directory");
    let roomy = history(&directory, SIZE_LIMIT);
    roomy
        .record(Path::new("/lost"), &texts("", "lost"), at(0))
        .expect("recorded");
    roomy.versions(Path::new("/lost")).expect("the versions")[0]
        .mark_overwritten()
        .expect("marked");
    roomy
        .record(Path::new("/kept"), &texts("", "kept"), at(20))
        .expect("recorded");

    let room_for_one = roomy.versions(Path::new("/lost")).expect("the versions")[0].size;
    history(&directory, room_for_one)
        .prune(at(30))
        .expect("pruned");

    assert_eq!(saved_texts(&roomy, "/lost"), ["lost"]);
    assert!(saved_texts(&roomy, "/kept").is_empty());
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_versions() {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    history
        .record(Path::new("/file"), &texts("", "secret"), at(0))
        .expect("recorded");
    let version = &history.versions(Path::new("/file")).expect("the versions")[0];
    let mode = |path: &Path| fs::metadata(path).expect("metadata").permissions().mode() & 0o777;

    assert_eq!(mode(&version.location), 0o600);
    assert_eq!(mode(version.location.parent().expect("a directory")), 0o700);
}

#[test]
fn a_history_that_cannot_be_written_says_so() {
    let directory = tempfile::tempdir().expect("a directory");
    fs::write(directory.path().join("history"), "a file, not a directory").expect("written");

    let error = history(&directory, SIZE_LIMIT).record(Path::new("/file"), &texts("", "a"), at(0));

    assert!(error.is_err());
}

#[test]
fn the_files_with_versions_are_listed() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    for path in ["/b", "/a"] {
        history
            .record(Path::new(path), &texts("", "mine"), at(0))
            .expect("recorded");
    }

    let paths = history.paths().expect("the paths");

    assert_eq!(paths, [PathBuf::from("/a"), PathBuf::from("/b")]);
}

#[test]
fn a_write_that_was_cut_off_leaves_the_rest_of_the_history() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    for path in ["/whole", "/cut"] {
        history
            .record(Path::new(path), &texts("", "mine"), at(0))
            .expect("recorded");
    }
    let cut = history.directory_of(Path::new("/cut"));
    fs::write(cut.join("cut.partial"), b"half").expect("written");
    fs::write(cut.join(PATH_FILE), [0xff]).expect("written");

    assert_eq!(
        history.paths().expect("the paths"),
        [PathBuf::from("/whole")]
    );
    assert_eq!(saved_texts(&history, "/cut"), ["mine"]);
    history
        .record(Path::new("/whole"), &texts("x", "more"), at(20))
        .expect("recorded");
}

fn save_overwritten(history: &History, path: &str, second: u64) {
    history
        .record(Path::new(path), &texts("", "lost"), at(second))
        .expect("recorded");
    history.versions(Path::new(path)).expect("the versions")[0]
        .mark_overwritten()
        .expect("marked");
}

#[test]
fn what_was_just_saved_stays_when_the_overwritten_fill_the_limit() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, 1);
    save_overwritten(&history, "/lost", 0);

    history
        .record(Path::new("/new"), &texts("", "new"), at(20))
        .expect("recorded");

    assert_eq!(saved_texts(&history, "/new"), ["new"]);
    assert!(saved_texts(&history, "/lost").is_empty());
}

#[test]
fn files_that_are_not_of_the_history_are_left_alone() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    let path = Path::new("/file");
    history
        .record(path, &texts("", "a"), at(0))
        .expect("recorded");
    fs::write(directory.path().join("history/.DS_Store"), b"Finder").expect("written");
    fs::write(history.directory_of(path).join("._x.version"), b"x").expect("written");

    history
        .record(path, &texts("", "b"), at(20))
        .expect("recorded");

    assert_eq!(saved_texts(&history, "/file"), ["a", "b"]);
    assert_eq!(
        history.paths().expect("the paths"),
        [PathBuf::from("/file")]
    );
}

#[test]
fn files_saved_at_the_same_time_are_all_recorded() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, 1);

    std::thread::scope(|scope| {
        for file in 0..4 {
            let history = &history;
            scope.spawn(move || {
                let path = PathBuf::from(format!("/file{file}"));
                for save in 0..200 {
                    history
                        .record(&path, &texts("", "mine"), at(save * 20))
                        .expect("recorded");
                }
            });
        }
    });
}

#[test]
fn nothing_of_a_file_stays_after_its_versions() {
    let directory = tempfile::tempdir().expect("a directory");
    let history = history(&directory, SIZE_LIMIT);
    history
        .record(Path::new("/private/name"), &texts("", "a"), at(0))
        .expect("recorded");

    history.prune(at(RETENTION.as_secs() + 1)).expect("pruned");

    let left = fs::read_dir(directory.path().join("history")).expect("the history");
    assert_eq!(left.count(), 0);
}
