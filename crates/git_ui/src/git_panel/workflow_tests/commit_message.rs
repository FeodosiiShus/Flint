use super::*;

pub(super) fn register_commit_languages(project: &Entity<Project>, cx: &mut TestAppContext) {
    project.read_with(cx, |project, _| {
        for name in ["Git Commit", "Git Commit Message"] {
            let config = language::LanguageConfig {
                name: name.into(),
                ..Default::default()
            };
            project
                .languages()
                .add(Arc::new(language::Language::new(config, None)));
        }
    });
}

impl Harness {
    fn message_language_name(&mut self) -> Option<String> {
        self.panel.read_with(&self.cx, |panel, cx| {
            let buffer = panel.commit_message.buffer().clone();
            buffer
                .read(cx)
                .language()
                .map(|language| language.name().to_string())
        })
    }
}

#[gpui::test]
async fn hash_lines_look_like_comments_only_when_they_come_from_the_template(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(&root, "a.txt", "a\n", "base");
    let template = "\n# Explain why.\n# Keep it short.\n";
    write(&root, ".git/commit-template", template);
    git(
        &root,
        &["config", "commit.template", ".git/commit-template"],
    );
    write(&root, "a.txt", "changed\n");
    let mut harness = Harness::open(cx, directory).await;
    harness.wait_for_changes(1).await;
    harness
        .wait_for("the commit template", |harness| {
            harness.message() == template
                && harness.message_language_name().as_deref() == Some("Git Commit")
        })
        .await;

    harness.set_message("#42 Fix login\n\n# Steps\ndone");
    harness
        .wait_for("a message of one's own", |harness| {
            harness.message_language_name().as_deref() == Some("Git Commit Message")
        })
        .await;
}
