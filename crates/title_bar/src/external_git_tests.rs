//! A branch that someone else checks out, as an agent or a terminal does, shows in the open
//! window. The system reports file events differently on macOS, so these run there too.

use std::{path::Path, sync::Arc, time::Duration};

use fs::{Fs as _, RealFs};
use gpui::{TestAppContext, VisualTestContext};
use project::Project;
use workspace::{AppState, MultiWorkspace};

use super::*;

const NEW_BRANCH: &str = "test/agents-local";

/// What happens around the window before the branch is checked out.
#[derive(Clone, Copy, PartialEq)]
enum Around {
    /// The Agents window watches the Git directory of a session's folder beside the editor.
    SessionWatches,
    /// It stops watching, as when the session moves to another folder or is put to sleep.
    SessionStopsWatching,
    /// The window is in the background and another project is open.
    Background,
}

#[allow(clippy::disallowed_methods)]
fn git(directory: &Path, arguments: &[&str]) {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The branch that the project's repository has, which the title bar and Git Log show.
fn known_branch(project: &Entity<Project>, cx: &mut VisualTestContext) -> Option<String> {
    project.read_with(cx, |project, cx| {
        let repository = project.active_repository(cx)?;
        let branch = repository.read(cx).branch.as_ref()?;
        Some(branch.name().to_string())
    })
}

/// Waits in real time too, which the events of the file system take.
#[allow(clippy::disallowed_methods)]
async fn wait_for_widget(branch: &str, project: &Entity<Project>, cx: &mut VisualTestContext) {
    let selector: &'static str = format!("TOOLBAR_WIDGET-{branch}").leak();
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.debug_bounds(selector).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    let known = known_branch(project, cx);
    if known.as_deref() == Some(branch) {
        panic!("the repository is on {branch}, but the title bar does not show it");
    }
    panic!(
        "no event for the change of HEAD reached the project: git is on {branch}, \
         the project still shows {known:?}"
    );
}

/// Opens `folders` as one project in a window with a title bar.
async fn open_window<'a>(
    fs: Arc<RealFs>,
    folders: &[&Path],
    cx: &'a mut TestAppContext,
) -> (Entity<Project>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        AppState::test(cx);
        PlatformTitleBar::init(cx);
    });
    let project = Project::test(fs, folders.iter().copied(), cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let title_bar = cx.new(|cx| TitleBar::new("title-bar", workspace, None, window, cx));
        workspace.set_titlebar_item(title_bar.into(), window, cx);
    });
    cx.update(|window, _| window.activate_window());
    (project, cx)
}

async fn check_out_outside(
    folder: &Path,
    git_directory: &Path,
    around: Around,
    cx: &mut TestAppContext,
) {
    let fs = RealFs::new(None, cx.executor());
    let (project, cx) = open_window(fs.clone(), &[folder], cx).await;
    wait_for_widget("main", &project, cx).await;
    let mut session_watch = Some(fs.watch(git_directory, Duration::from_millis(100)).await);
    let (_other_directory, other) = repository();
    let _other_project = match around {
        Around::SessionWatches => None,
        Around::SessionStopsWatching => {
            session_watch.take();
            None
        }
        Around::Background => {
            cx.deactivate_window();
            Some(Project::test(fs.clone(), [other.as_path()], cx).await)
        }
    };
    cx.run_until_parked();

    git(folder, &["checkout", "-b", NEW_BRANCH]);
    std::fs::write(folder.join("a.txt"), "two\n").expect("the file is written");

    wait_for_widget(NEW_BRANCH, &project, cx).await;
    // Git Log marks the current branch from this list.
    let current = project.read_with(cx, |project, cx| {
        let repository = project.active_repository(cx).expect("a repository");
        repository
            .read(cx)
            .branch_list
            .iter()
            .find(|branch| branch.is_head)
            .map(|branch| branch.name().to_string())
    });
    assert_eq!(current.as_deref(), Some(NEW_BRANCH));
}

fn repository() -> (tempfile::TempDir, std::path::PathBuf) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists");
    let app = root.join("app");
    std::fs::create_dir(&app).expect("the folder is made");
    git(&app, &["init", "-b", "main"]);
    std::fs::write(app.join("a.txt"), "one\n").expect("the file is written");
    git(&app, &["add", "a.txt"]);
    git(&app, &["commit", "-m", "first"]);
    (directory, app)
}

#[gpui::test]
async fn external_git_branch_of_a_folder_shows(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    check_out_outside(&app, &app.join(".git"), Around::SessionWatches, cx).await;
}

#[gpui::test]
async fn external_git_branch_of_a_linked_worktree_shows(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    let linked = app.with_file_name("linked");
    let path = linked.to_str().expect("a UTF-8 path");
    git(&app, &["worktree", "add", "-b", "linked", path]);
    cx.executor().allow_parking();
    // Until the linked worktree is on `main`, as the other test starts.
    git(&app, &["checkout", "--detach"]);
    git(&linked, &["checkout", "main"]);
    check_out_outside(
        &linked,
        &app.join(".git/worktrees/linked"),
        Around::SessionWatches,
        cx,
    )
    .await;
}

#[cfg(unix)]
#[gpui::test]
async fn external_git_branch_of_a_folder_opened_through_a_symlink_shows(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    let link = app.with_file_name("link");
    std::os::unix::fs::symlink(&app, &link).expect("the link is made");
    check_out_outside(&link, &app.join(".git"), Around::SessionWatches, cx).await;
}

#[gpui::test]
async fn external_git_branch_shows_after_a_session_stops_watching(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    check_out_outside(&app, &app.join(".git"), Around::SessionStopsWatching, cx).await;
}

#[cfg(unix)]
#[gpui::test]
async fn external_git_branch_shows_through_a_symlink_after_a_session_stops_watching(
    cx: &mut TestAppContext,
) {
    let (_directory, app) = repository();
    let link = app.with_file_name("link");
    std::os::unix::fs::symlink(&app, &link).expect("the link is made");
    check_out_outside(&link, &app.join(".git"), Around::SessionStopsWatching, cx).await;
}

#[gpui::test]
async fn external_git_branch_shows_in_the_background_beside_another_project(
    cx: &mut TestAppContext,
) {
    let (_directory, app) = repository();
    check_out_outside(&app, &app.join(".git"), Around::Background, cx).await;
}

#[gpui::test]
async fn external_git_branch_of_a_subfolder_shows(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    let subfolder = app.join("packages/web");
    std::fs::create_dir_all(&subfolder).expect("the subfolder is made");
    check_out_outside(&subfolder, &app.join(".git"), Around::SessionWatches, cx).await;
}

#[gpui::test]
async fn external_git_branch_of_a_subfolder_of_a_linked_worktree_shows(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    let linked = app.with_file_name("linked");
    git(&app, &["checkout", "--detach"]);
    let path = linked.to_str().expect("a UTF-8 path");
    git(&app, &["worktree", "add", path, "main"]);
    let subfolder = linked.join("packages/web");
    std::fs::create_dir_all(&subfolder).expect("the subfolder is made");
    check_out_outside(
        &subfolder,
        &app.join(".git/worktrees/linked"),
        Around::SessionStopsWatching,
        cx,
    )
    .await;
}

#[cfg(unix)]
#[gpui::test]
async fn external_git_branch_of_a_folder_whose_git_directory_is_a_symlink_shows(
    cx: &mut TestAppContext,
) {
    let (_directory, app) = repository();
    let store = app.with_file_name("store");
    std::fs::rename(app.join(".git"), &store).expect("the Git directory moves");
    std::os::unix::fs::symlink(&store, app.join(".git")).expect("the link is made");
    check_out_outside(&app, &store, Around::SessionStopsWatching, cx).await;
}

#[gpui::test]
async fn external_git_branch_of_a_submodule_shows(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    let (_other_directory, library) = repository();
    let url = library.to_str().expect("a UTF-8 path");
    let allow_file = "protocol.file.allow=always";
    git(
        &app,
        &["-c", allow_file, "submodule", "add", url, "library"],
    );
    check_out_outside(
        &app.join("library"),
        &app.join(".git/modules/library"),
        Around::SessionStopsWatching,
        cx,
    )
    .await;
}

/// Checks out a branch in each repository in turn. The title bar names the active one, and Git
/// Log and the Commit view list the others too.
async fn check_out_in_each(folders: &[&Path], repositories: &[&Path], cx: &mut TestAppContext) {
    let fs = RealFs::new(None, cx.executor());
    let (project, cx) = open_window(fs, folders, cx).await;
    for (index, repository) in repositories.iter().enumerate() {
        wait_for_branch_of(repository, "main", &project, cx).await;
        let branch = format!("branch-{index}");
        git(repository, &["checkout", "-b", &branch]);
        wait_for_branch_of(repository, &branch, &project, cx).await;
        project.update(cx, |project, cx| {
            let found = repository_at(project, repository, cx).expect("the repository is known");
            found.update(cx, |found, cx| found.set_as_active_repository(cx));
        });
        wait_for_widget(&branch, &project, cx).await;
    }
}

fn repository_at(
    project: &Project,
    work_directory: &Path,
    cx: &App,
) -> Option<Entity<project::git_store::Repository>> {
    project
        .repositories(cx)
        .values()
        .find(|repository| repository.read(cx).work_directory_abs_path.as_ref() == work_directory)
        .cloned()
}

#[allow(clippy::disallowed_methods)]
async fn wait_for_branch_of(
    work_directory: &Path,
    expected: &str,
    project: &Entity<Project>,
    cx: &mut VisualTestContext,
) {
    let mut known = None;
    for _ in 0..1000 {
        cx.run_until_parked();
        known = project.read_with(cx, |project, cx| {
            let repository = repository_at(project, work_directory, cx)?;
            let branch = repository.read(cx).branch.as_ref()?;
            Some(branch.name().to_string())
        });
        if known.as_deref() == Some(expected) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!(
        "git is on {expected} in {}, but the project shows {known:?}",
        work_directory.display()
    );
}

#[gpui::test]
async fn external_git_branches_of_several_repositories_in_a_folder_show(cx: &mut TestAppContext) {
    let (_directory, first) = repository();
    let root = first.with_file_name("");
    let second = first.with_file_name("second");
    let url = first.to_str().expect("a UTF-8 path");
    git(&root, &["clone", url, "second"]);
    check_out_in_each(&[&root], &[&first, &second], cx).await;
}

#[gpui::test]
async fn external_git_branches_of_several_folders_of_a_project_show(cx: &mut TestAppContext) {
    let (_directory, first) = repository();
    let (_other_directory, second) = repository();
    check_out_in_each(&[&first, &second], &[&first, &second], cx).await;
}

#[gpui::test]
async fn external_git_branch_shows_in_a_folder_that_becomes_a_repository(cx: &mut TestAppContext) {
    let (directory, _app) = repository();
    let folder = directory
        .path()
        .canonicalize()
        .expect("the directory exists")
        .join("plain");
    std::fs::create_dir(&folder).expect("the folder is made");
    let fs = RealFs::new(None, cx.executor());
    let (project, cx) = open_window(fs, &[&folder], cx).await;
    cx.run_until_parked();

    git(&folder, &["init", "-b", "main"]);
    git(&folder, &["commit", "--allow-empty", "-m", "first"]);
    wait_for_widget("main", &project, cx).await;
    git(&folder, &["checkout", "-b", NEW_BRANCH]);
    wait_for_widget(NEW_BRANCH, &project, cx).await;
}

#[gpui::test]
async fn branch_widget_follows_a_file_of_a_worktree_inside_the_project(cx: &mut TestAppContext) {
    let (_directory, app) = repository();
    git(&app, &["worktree", "add", "-b", "nested", "nested"]);
    cx.executor().allow_parking();
    cx.update(|cx| {
        AppState::test(cx);
        PlatformTitleBar::init(cx);
        editor::init(cx);
    });
    let fs = RealFs::new(None, cx.executor());
    let project = Project::test(fs, [app.as_path()], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update_in(cx, |workspace, window, cx| {
        let title_bar = cx.new(|cx| TitleBar::new("title-bar", workspace, None, window, cx));
        workspace.set_titlebar_item(title_bar.into(), window, cx);
    });
    cx.update(|window, _| window.activate_window());
    wait_for_widget("main", &project, cx).await;

    workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_abs_path(
                app.join("nested/a.txt"),
                workspace::OpenOptions::default(),
                window,
                cx,
            )
        })
        .await
        .expect("the file of the nested worktree opens");

    // Git Log and its Cherry-Pick work on the active repository, so the widget names its branch.
    wait_for_widget("nested", &project, cx).await;
    assert_eq!(known_branch(&project, cx).as_deref(), Some("nested"));
}
