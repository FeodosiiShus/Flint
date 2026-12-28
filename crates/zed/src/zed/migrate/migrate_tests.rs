use std::path::Path;

use fs::Fs;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use workspace::{AppState, MultiWorkspace};

use super::MigrationBanner;
use crate::zed::tests::init_test;

struct MigrationFixture {
    fs: std::sync::Arc<dyn Fs>,
    window: gpui::WindowHandle<MultiWorkspace>,
    cx: VisualTestContext,
}

impl MigrationFixture {
    /// Opens `file`, which has to exist with outdated content, in an app window.
    async fn open(
        file: &Path,
        app_state: std::sync::Arc<AppState>,
        cx: &mut TestAppContext,
    ) -> Self {
        cx.update(|cx| <dyn Fs>::set_global(app_state.fs.clone(), cx));
        cx.update(|cx| {
            workspace::open_paths(
                &[file.to_path_buf()],
                app_state.clone(),
                Default::default(),
                cx,
            )
        })
        .await
        .expect("the file opens");
        cx.run_until_parked();
        let window = cx.windows()[0]
            .downcast::<MultiWorkspace>()
            .expect("the app opened a workspace window");
        let cx = VisualTestContext::from_window(window.into(), cx);
        Self {
            fs: app_state.fs.clone(),
            window,
            cx,
        }
    }

    fn click_backup_and_update(&mut self) {
        let button = self
            .cx
            .debug_bounds("BACKUP_AND_MIGRATE")
            .expect("the banner offers to update the file");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    async fn text(&self, path: &Path) -> String {
        self.fs.load(path).await.expect("the file can be read")
    }

    fn notifications(&mut self) -> usize {
        self.window
            .read_with(&self.cx, |multi_workspace, cx| {
                multi_workspace
                    .workspace()
                    .read(cx)
                    .notification_ids()
                    .len()
            })
            .expect("the window is open")
    }
}

struct MigratedFile {
    path: &'static Path,
    backup: &'static Path,
    old_text: &'static str,
    new_text: &'static str,
}

fn settings() -> MigratedFile {
    MigratedFile {
        path: paths::settings_file(),
        backup: paths::settings_backup_file(),
        old_text: r#"{ "restore_on_startup": "welcome" }"#,
        new_text: r#"{ "restore_on_startup": "launchpad" }"#,
    }
}

fn keymap() -> MigratedFile {
    MigratedFile {
        path: paths::keymap_file(),
        backup: paths::keymap_backup_file(),
        old_text: r#"[{ "bindings": { "cmd-1": ["workspace::ActivatePaneInDirection", "Up"] } }]"#,
        new_text: r#"[{ "bindings": { "cmd-1": "workspace::ActivatePaneUp" } }]"#,
    }
}

async fn backs_up_and_updates(file: MigratedFile, cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.create_dir(paths::config_dir())
        .await
        .expect("the folder");
    fs.insert_file(file.path, file.old_text.into()).await;
    let mut fixture = MigrationFixture::open(file.path, app_state, cx).await;

    fixture.click_backup_and_update();

    assert_eq!(fixture.text(file.path).await, file.new_text);
    assert_eq!(fixture.text(file.backup).await, file.old_text);
    assert_eq!(fixture.notifications(), 0);
}

async fn keeps_a_symlink(file: MigratedFile, cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    let target = Path::new(util::path!("/dotfiles/linked.json"));
    fs.create_dir(paths::config_dir())
        .await
        .expect("the folder");
    fs.create_dir(Path::new(util::path!("/dotfiles")))
        .await
        .expect("the folder");
    fs.insert_file(target, file.old_text.into()).await;
    fs.create_symlink(file.path, target.to_path_buf())
        .await
        .expect("the link");
    let mut fixture = MigrationFixture::open(file.path, app_state.clone(), cx).await;

    fixture.click_backup_and_update();

    assert_eq!(
        app_state
            .fs
            .read_link(file.path)
            .await
            .expect("still a link"),
        target
    );
    assert_eq!(fixture.text(target).await, file.new_text);
    assert_eq!(fixture.text(file.backup).await, file.old_text);
}

async fn leaves_the_file_without_a_backup(file: MigratedFile, cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.create_dir(paths::config_dir())
        .await
        .expect("the folder");
    fs.insert_file(file.path, file.old_text.into()).await;
    // A folder in the backup's place: the backup can't be written.
    fs.create_dir(file.backup).await.expect("the folder");
    let mut fixture = MigrationFixture::open(file.path, app_state, cx).await;

    fixture.click_backup_and_update();

    assert_eq!(fixture.text(file.path).await, file.old_text);
    assert_eq!(fixture.notifications(), 1);
}

#[gpui::test]
async fn a_narrow_window_keeps_the_banner_low_with_its_button_in_view(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let file = settings();
    app_state
        .fs
        .create_dir(file.path.parent().expect("the file has a folder"))
        .await
        .expect("the folder is created");
    app_state
        .fs
        .atomic_write(file.path.to_path_buf(), file.old_text.to_string())
        .await
        .expect("the file is written");
    let mut fixture = MigrationFixture::open(file.path, app_state, cx).await;
    let width = gpui::px(320.);
    fixture
        .cx
        .simulate_resize(gpui::size(width, gpui::px(700.)));
    fixture.cx.run_until_parked();

    let button = fixture
        .cx
        .debug_bounds("BACKUP_AND_MIGRATE")
        .expect("the banner offers to update the file");
    assert!(button.right() <= width, "{button:?}");
    let toolbar = fixture
        .cx
        .debug_bounds("pane_toolbar")
        .expect("the banner lies in the toolbar");
    assert!(
        button.bottom() <= toolbar.bottom(),
        "{button:?} {toolbar:?}"
    );
    let text = fixture
        .cx
        .debug_bounds("MIGRATION_TEXT")
        .expect("the banner says what is outdated");
    assert!(text.size.width >= width / 2., "{text:?}");
}

#[gpui::test]
async fn updating_settings_backs_up_the_old_text(cx: &mut TestAppContext) {
    backs_up_and_updates(settings(), cx).await;
}

#[gpui::test]
async fn updating_the_keymap_backs_up_the_old_text(cx: &mut TestAppContext) {
    backs_up_and_updates(keymap(), cx).await;
}

#[gpui::test]
async fn updating_linked_settings_keeps_the_link(cx: &mut TestAppContext) {
    keeps_a_symlink(settings(), cx).await;
}

#[gpui::test]
async fn updating_a_linked_keymap_keeps_the_link(cx: &mut TestAppContext) {
    keeps_a_symlink(keymap(), cx).await;
}

#[gpui::test]
async fn settings_stay_if_they_cannot_be_backed_up(cx: &mut TestAppContext) {
    leaves_the_file_without_a_backup(settings(), cx).await;
}

#[gpui::test]
async fn the_keymap_stays_if_it_cannot_be_backed_up(cx: &mut TestAppContext) {
    leaves_the_file_without_a_backup(keymap(), cx).await;
}

#[gpui::test]
async fn a_banner_without_a_migration_does_not_lock_its_button(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.create_dir(paths::config_dir())
        .await
        .expect("the folder");
    let file = settings();
    fs.insert_file(file.path, file.old_text.into()).await;
    let mut fixture = MigrationFixture::open(file.path, app_state, cx).await;
    let workspace = fixture
        .window
        .read_with(&fixture.cx, |multi_workspace, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the window is open");
    let (banner, banner_cx) = fixture
        .cx
        .add_window_view(|_, cx| MigrationBanner::new(workspace.downgrade(), cx));
    let button = banner_cx
        .debug_bounds("BACKUP_AND_MIGRATE")
        .expect("the banner offers its button");
    banner_cx.simulate_click(button.center(), Modifiers::none());
    banner_cx.run_until_parked();
    banner.read_with(banner_cx, |banner, _| {
        assert!(!banner.writing, "the button is not left disabled");
    });
}
