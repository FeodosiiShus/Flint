use std::fs;

use gpui::TestAppContext;
use project::Project;

use super::{following::find_checkout, *};
use crate::{thread::DiffLine, worktree_scenario_tests::git};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ListedFile {
    path: PathBuf,
    is_new: bool,
    added: usize,
    removed: usize,
    renamed_from: Option<PathBuf>,
}

struct Checkout {
    _directory: tempfile::TempDir,
    root: PathBuf,
}

impl Checkout {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory
            .path()
            .canonicalize()
            .expect("the directory exists")
            .join("app");
        fs::create_dir(&root).expect("the folder is made");
        git(&root, &["init", "-b", "main"]);
        git(&root, &["config", "core.autocrlf", "false"]);
        let checkout = Self {
            _directory: directory,
            root,
        };
        for (path, content) in files {
            checkout.write(path, content);
        }
        git(&checkout.root, &["add", "--all"]);
        git(&checkout.root, &["commit", "--allow-empty", "-m", "first"]);
        checkout
    }

    fn write(&self, path: &str, content: &[u8]) {
        let path = self.root.join(path);
        let folder = path.parent().expect("the file has a folder");
        fs::create_dir_all(folder).expect("the folder is made");
        fs::write(path, content).expect("the file is written");
    }

    fn remove(&self, path: &str) {
        fs::remove_file(self.root.join(path)).expect("the file is removed");
    }
}

struct BothWindows {
    changes: Entity<FolderChanges>,
    editor: Entity<Project>,
}

impl BothWindows {
    async fn open(folder: &Path, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| {
            settings::init(cx);
        });
        let changes = open_changes(folder, cx).await;
        let editor = Project::test(::fs::RealFs::new(None, cx.executor()), [folder], cx).await;
        editor
            .update(cx, |editor, cx| editor.git_scans_complete(cx))
            .await;
        Self { changes, editor }
    }

    async fn assert_show_the_same(&self, cx: &mut TestAppContext) -> Vec<ListedFile> {
        refreshed(&self.changes, Refresh::Everything, cx).await;
        let repository = self
            .editor
            .read_with(cx, |editor, cx| editor.active_repository(cx))
            .expect("the editor has the repository");
        repository
            .update(cx, |repository, cx| {
                repository.rescan(cx);
                repository.barrier()
            })
            .await
            .expect("the editor reads the repository");
        let in_editor = repository.read_with(cx, |repository, _| {
            let mut files = repository
                .cached_status()
                .map(|entry| {
                    let stat = entry.diff_stat.unwrap_or_default();
                    ListedFile {
                        path: repository.repo_path_to_abs_path(&entry.repo_path),
                        is_new: entry.status.is_created(),
                        added: stat.added as usize,
                        removed: stat.deleted as usize,
                        renamed_from: None,
                    }
                })
                .collect::<Vec<_>>();
            files.sort();
            files
        });
        let in_agents = listed(&self.changes, cx);
        let renamed_sources = in_agents
            .iter()
            .filter_map(|file| file.renamed_from.clone())
            .collect::<Vec<_>>();
        let renamed_targets = in_agents
            .iter()
            .filter(|file| file.renamed_from.is_some())
            .map(|file| file.path.clone())
            .collect::<Vec<_>>();
        let mut comparable_editor = in_editor;
        comparable_editor.retain(|file| {
            !renamed_sources.contains(&file.path) && !renamed_targets.contains(&file.path)
        });
        let mut comparable_agents = in_agents.clone();
        comparable_agents.retain(|file| file.renamed_from.is_none());
        assert_eq!(comparable_agents, comparable_editor);
        self.assert_lines_add_up(cx);
        in_agents
    }

    fn assert_lines_add_up(&self, cx: &mut TestAppContext) {
        self.changes.read_with(cx, |changes, _| {
            for file in changes.files() {
                if matches!(
                    file.diff.lines.as_ref(),
                    [DiffLine::Hunk(note)] if !note.starts_with("@@")
                ) {
                    continue;
                }
                let count = |is_counted: fn(&DiffLine) -> bool| {
                    file.diff
                        .lines
                        .iter()
                        .filter(|line| is_counted(line))
                        .count()
                };
                assert_eq!(file.diff.state, DiffState::Ready, "{:?}", file.diff.path());
                assert_eq!(
                    (
                        count(|line| matches!(line, DiffLine::Added(_))),
                        count(|line| matches!(line, DiffLine::Removed(_))),
                    ),
                    (file.diff.added, file.diff.removed),
                    "the lines shown for {:?} are those that Git counts",
                    file.diff.path()
                );
            }
        });
    }
}

async fn open_changes(folder: &Path, cx: &mut TestAppContext) -> Entity<FolderChanges> {
    let real_fs: Arc<dyn Fs> = ::fs::RealFs::new(None, cx.executor());
    let git_binary = which::which("git").expect("git is installed");
    let (found, real_work_directory) =
        find_checkout(real_fs.clone(), folder, Some(git_binary.as_path()))
            .await
            .expect("the folder can be read")
            .expect("the folder is in a repository");
    let changes = cx.new(|cx| FolderChanges::new(found, real_work_directory, real_fs, cx));
    changes.update(cx, |changes, cx| changes.set_shown(true, cx));
    refreshed(&changes, Refresh::Everything, cx).await;
    changes
}

async fn refreshed(changes: &Entity<FolderChanges>, refresh: Refresh, cx: &mut TestAppContext) {
    let reading = changes.update(cx, |changes, cx| {
        changes.refresh(refresh, cx);
        changes.refresh.take()
    });
    if let Some(reading) = reading {
        reading.await;
    }
}

fn listed(changes: &Entity<FolderChanges>, cx: &mut TestAppContext) -> Vec<ListedFile> {
    changes.read_with(cx, |changes, _| {
        let mut files = changes
            .files()
            .iter()
            .map(|file| ListedFile {
                path: file.diff.path().to_path_buf(),
                is_new: file.diff.file.old_text.is_none(),
                added: file.diff.added,
                removed: file.diff.removed,
                renamed_from: file.diff.renamed_from.clone(),
            })
            .collect::<Vec<_>>();
        files.sort();
        files
    })
}

fn names(files: &[ListedFile], root: &Path) -> Vec<String> {
    files
        .iter()
        .map(|file| {
            file.path
                .strip_prefix(root)
                .expect("the file is in the repository")
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn lines(range: std::ops::RangeInclusive<usize>) -> String {
    range.map(|line| format!("line {line}\n")).collect()
}

#[gpui::test]
async fn every_kind_of_change_is_listed_as_in_the_editor(cx: &mut TestAppContext) {
    let numbered = lines(1..=40);
    let checkout = Checkout::new(&[
        (".gitignore", b"target/\n"),
        ("modified.txt", numbered.as_bytes()),
        ("staged.txt", numbered.as_bytes()),
        ("staged and edited.txt", numbered.as_bytes()),
        ("deleted.txt", b"one\ntwo\n"),
        ("removed from index.txt", b"one\ntwo\nthree\n"),
        ("renamed.txt", numbered.as_bytes()),
        ("crlf.txt", b"one\r\ntwo\r\nthree\r\n"),
        ("line endings.txt", b"one\ntwo\n"),
        ("no newline.txt", b"one\ntwo"),
        ("emptied.txt", b"one\n"),
        ("picture.bin", &[0, 1, 2, 3]),
        ("folder/\u{fc}ber.txt", b"one\n"),
        ("unchanged.txt", b"same\n"),
    ]);
    checkout.write(
        "modified.txt",
        numbered
            .replace("line 3\n", "line three\n")
            .replace("line 30\n", "")
            .as_bytes(),
    );
    checkout.write("staged.txt", format!("{numbered}more\n").as_bytes());
    git(&checkout.root, &["add", "staged.txt"]);
    checkout.write(
        "staged and edited.txt",
        format!("{numbered}more\n").as_bytes(),
    );
    git(&checkout.root, &["add", "staged and edited.txt"]);
    checkout.write(
        "staged and edited.txt",
        format!("first\n{numbered}more\n").as_bytes(),
    );
    checkout.remove("deleted.txt");
    git(&checkout.root, &["rm", "--quiet", "removed from index.txt"]);
    git(&checkout.root, &["mv", "renamed.txt", "new name.txt"]);
    checkout.write("crlf.txt", b"one\r\n2\r\nthree\r\n");
    checkout.write("line endings.txt", b"one\r\ntwo\r\n");
    checkout.write("no newline.txt", b"one\ntwo\n");
    checkout.write("emptied.txt", b"");
    checkout.write("picture.bin", &[0, 9, 9, 9]);
    checkout.write("folder/\u{fc}ber.txt", b"two\n");
    checkout.write("untracked.txt", b"untracked\n");
    checkout.write("untracked folder/deep/file.txt", b"deep\n");
    checkout.write("empty.txt", b"");
    checkout.write("intended.txt", b"intended\n");
    git(&checkout.root, &["add", "--intent-to-add", "intended.txt"]);
    checkout.write("target/output.txt", b"ignored\n");
    std::os::unix::fs::symlink("unchanged.txt", checkout.root.join("link"))
        .expect("the link is made");

    let windows = BothWindows::open(&checkout.root, cx).await;
    let files = windows.assert_show_the_same(cx).await;

    assert_eq!(
        names(&files, &checkout.root),
        [
            "crlf.txt",
            "deleted.txt",
            "emptied.txt",
            "empty.txt",
            "folder/\u{fc}ber.txt",
            "intended.txt",
            "line endings.txt",
            "link",
            "modified.txt",
            "new name.txt",
            "no newline.txt",
            "picture.bin",
            "removed from index.txt",
            "staged and edited.txt",
            "staged.txt",
            "untracked folder/deep/file.txt",
            "untracked.txt",
        ]
    );
}

#[gpui::test]
async fn a_plain_worktree_rename_is_one_entry_on_every_refresh(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("old.txt", b"line one\nline two\n")]);
    let old_path = checkout.root.join("old.txt");
    let new_path = checkout.root.join("new.txt");
    fs::rename(&old_path, &new_path).expect("the file is moved");
    cx.executor().allow_parking();
    let changes = open_changes(&checkout.root, cx).await;
    for _ in 0..2 {
        refreshed(&changes, Refresh::Everything, cx).await;
        changes.read_with(cx, |changes, _| {
            let files = changes.files();
            assert_eq!(files.len(), 1, "the rename is one entry");
            let file = &files[0];
            assert_eq!(file.diff.path(), new_path.as_path());
            assert_eq!(file.diff.renamed_from.as_deref(), Some(old_path.as_path()));
            assert_eq!(file.diff.state, DiffState::Ready);
            assert_eq!((file.diff.added, file.diff.removed), (0, 0));
        });
    }
}

#[gpui::test]
async fn git_run_by_another_program_changes_both_lists_alike(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n"), ("b.txt", b"one\n")]);
    checkout.write("a.txt", b"two\n");
    checkout.write("new.txt", b"new\n");
    let windows = BothWindows::open(&checkout.root, cx).await;
    let names_after = async |arguments: &[&str], cx: &mut TestAppContext| {
        if !arguments.is_empty() {
            git(&checkout.root, arguments);
        }
        let files = windows.assert_show_the_same(cx).await;
        names(&files, &checkout.root)
    };

    assert_eq!(names_after(&[], cx).await, ["a.txt", "new.txt"]);
    assert!(
        names_after(&["stash", "--include-untracked"], cx)
            .await
            .is_empty()
    );
    assert_eq!(
        names_after(&["stash", "pop"], cx).await,
        ["a.txt", "new.txt"]
    );
    assert_eq!(
        names_after(&["commit", "--quiet", "-am", "second"], cx).await,
        ["new.txt"]
    );
    assert_eq!(
        names_after(&["reset", "--soft", "HEAD~1"], cx).await,
        ["a.txt", "new.txt"]
    );
    assert_eq!(
        names_after(&["checkout", "--quiet", "--", "."], cx).await,
        ["a.txt", "new.txt"]
    );
    assert_eq!(
        names_after(&["reset", "--quiet", "--hard"], cx).await,
        ["new.txt"]
    );
    names_after(&["switch", "--quiet", "-c", "topic"], cx).await;
    windows.changes.read_with(cx, |changes, _| {
        assert_eq!(
            changes.branch().map(|branch| branch.as_ref()),
            Some("topic")
        );
    });
}

#[gpui::test]
async fn a_checkout_that_changes_no_file_is_told(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n")]);
    cx.executor().allow_parking();
    let changes = open_changes(&checkout.root, cx).await;
    let told = std::rc::Rc::new(std::cell::Cell::new(0));
    let _subscription = cx.update(|cx| {
        cx.observe(&changes, {
            let told = told.clone();
            move |_, _| told.set(told.get() + 1)
        })
    });

    refreshed(&changes, Refresh::Everything, cx).await;
    cx.run_until_parked();
    assert_eq!(told.get(), 0, "nothing changed");

    git(&checkout.root, &["switch", "--quiet", "-c", "topic"]);
    refreshed(&changes, Refresh::Everything, cx).await;
    cx.run_until_parked();
    assert!(told.get() > 0, "the window hears of the other branch");
}

#[gpui::test]
async fn an_edit_that_keeps_the_counts_shows_its_new_text(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n")]);
    checkout.write("a.txt", b"two\n");
    let windows = BothWindows::open(&checkout.root, cx).await;
    windows.assert_show_the_same(cx).await;

    checkout.write("a.txt", b"three\n");
    refreshed(&windows.changes, Refresh::Files, cx).await;

    windows.changes.read_with(cx, |changes, _| {
        let file = changes.files().first().expect("the file is listed");
        assert_eq!(file.diff.file.new_text, "three\n");
        assert_eq!(file.version, 2, "the file on disk is another one");
        assert!(
            file.diff
                .lines
                .contains(&DiffLine::Added("three".to_string()))
        );
    });
}

#[gpui::test]
async fn a_linked_worktree_is_a_checkout_of_its_own(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n"), ("packages/web/b.txt", b"one\n")]);
    git(
        &checkout.root,
        &["worktree", "add", "--quiet", "-b", "topic", "trees/topic"],
    );
    let worktree = checkout.root.join("trees/topic");
    fs::write(worktree.join("a.txt"), "two\n").expect("the file is written");

    let in_worktree = BothWindows::open(&worktree.join("packages/web"), cx).await;
    let files = in_worktree.assert_show_the_same(cx).await;
    assert_eq!(names(&files, &worktree), ["a.txt"]);
    in_worktree.changes.read_with(cx, |changes, cx| {
        assert!(changes.repository().read(cx).is_linked_worktree());
    });

    let in_main = open_changes(&checkout.root, cx).await;
    in_main.read_with(cx, |changes, _| {
        assert!(changes.files().is_empty());
        assert!(
            changes.nested_folders().is_empty(),
            "the worktree of another session is not part of this folder"
        );
    });
}

#[gpui::test]
async fn repositories_inside_the_folder_are_found(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n")]);
    let inner = checkout.root.join("vendor/inner");
    fs::create_dir_all(&inner).expect("the folder is made");
    git(&inner, &["init", "-b", "main"]);
    fs::write(inner.join("b.txt"), "one\n").expect("the file is written");

    cx.executor().allow_parking();
    let changes = open_changes(&checkout.root, cx).await;
    changes.read_with(cx, |changes, _| {
        assert_eq!(changes.nested_folders(), std::slice::from_ref(&inner));
        assert!(changes.files().is_empty());
    });
    let inner_changes = open_changes(&inner, cx).await;
    assert_eq!(
        names(&listed(&inner_changes, cx), &inner),
        ["b.txt"],
        "a repository without a commit lists its files"
    );
}

#[gpui::test]
async fn a_removed_worktree_has_no_changes(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n")]);
    let worktree = checkout.root.join("trees/topic");
    git(
        &checkout.root,
        &["worktree", "add", "--quiet", "-b", "topic", "trees/topic"],
    );
    fs::write(worktree.join("a.txt"), "two\n").expect("the file is written");
    cx.executor().allow_parking();
    let changes = open_changes(&worktree, cx).await;
    assert_eq!(names(&listed(&changes, cx), &worktree), ["a.txt"]);

    git(
        &checkout.root,
        &["worktree", "remove", "--force", "trees/topic"],
    );
    refreshed(&changes, Refresh::Files, cx).await;
    assert!(listed(&changes, cx).is_empty());
}

#[gpui::test]
async fn an_error_while_loading_committed_texts_is_kept(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n")]);
    let blob = git(&checkout.root, &["rev-parse", "HEAD:a.txt"]);
    let object = checkout
        .root
        .join(".git/objects")
        .join(&blob[..2])
        .join(&blob[2..]);
    std::fs::remove_file(&object).expect("the object exists");
    std::fs::write(&object, b"corrupt").expect("the object is written");
    checkout.write("a.txt", b"two changed\n");
    cx.executor().allow_parking();
    let changes = open_changes(&checkout.root, cx).await;
    changes.read_with(cx, |changes, _| {
        assert_eq!(
            changes.files().len(),
            1,
            "Git status still lists the changed file"
        );
        assert!(
            changes.error().is_some(),
            "the error while loading the committed text is kept"
        );
    });
}

#[gpui::test]
async fn hidden_folders_have_counts_without_texts(cx: &mut TestAppContext) {
    let checkout = Checkout::new(&[("a.txt", b"one\n")]);
    checkout.write("a.txt", b"one\ntwo\n");
    cx.executor().allow_parking();
    let changes = open_changes(&checkout.root, cx).await;
    changes.update(cx, |changes, cx| changes.set_shown(false, cx));
    checkout.write("b.txt", b"one\ntwo\nthree\n");
    refreshed(&changes, Refresh::Files, cx).await;

    changes.read_with(cx, |changes, _| {
        let file = changes
            .files()
            .iter()
            .find(|file| file.diff.path().ends_with("b.txt"))
            .expect("the file is listed");
        assert_eq!((file.diff.added, file.diff.removed), (3, 0));
        assert_eq!(file.diff.state, DiffState::Pending);
        assert_eq!(file.diff.file.new_text, "");
    });
}
