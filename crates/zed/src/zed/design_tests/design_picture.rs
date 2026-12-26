//! Draws the code window and the Agents window in the state of the design pictures, for
//! `script/design-picture`.

use std::path::PathBuf;

use fs::Fs as _;
use git::repository::UpstreamTracking;
use git::repository::UpstreamTrackingStatus;
use theme::ActiveTheme as _;
use workspace::{AppState, OpenOptions, open_paths};

use super::*;

const WINDOW: Size<Pixels> = Size {
    width: px(1134.),
    height: px(709.),
};
const ROOT: &str = path!("/web-app");
const WORKTREE_ROOT: &str = path!("/web-app-fix-login");

const SKILL: &str = "\
---
name: css-best-practices
description: How we write CSS in this project. Use it whenever you create or change a CSS file.
---

# CSS Best Practices

This skill describes how to write CSS in our monorepo. We use PostCSS together with `css-modules`.

## Core Technologies

- **CSS Modules:** Local class names for every component.
- **PostCSS:** Runs plugins such as `postcss-nested`, `postcss-mixins`, `postcss-import` and `autoprefixer`.
- **Shared config:** Variables, media queries and mixins in one package.

## Quick Start

1. **Create the file:** Put a CSS file next to your component.
   - In `apps/web/**`, name it `my-component.module.css`.
   - In `packages/**`, name it `my-component.css`.
2. **Import it:** In your `.tsx` file, write `import styles from './my-component.module.css';`
3. **Use it:** Read the class names from the `styles` object.

## Procedural Guidance

### 1. Use the shared configuration

Do not hardcode colors, font sizes or media queries. Use the variables from `css-config`.

- **Variables:** See [variables.md](references/variables.md) for the list.
- **Media queries:** Use `@media (--breakpoint-name)` for responsive design.

### 2. Typography and colors

Prefer the global utility classes over custom styles whenever you can.
";

const BUTTON_BEFORE: &str = "\
import { clsx } from 'clsx';
import type { ComponentProps } from 'react';

import styles from './button.module.css';

interface ButtonProps extends ComponentProps<'button'> {
}

export function Button({ size = 'medium', isLoading, className, ...props }: ButtonProps) {
  return (
    <button
      className={clsx(styles.button, className)}
      {...props}
    />
  );
}
";

const BUTTON: &str = "\
import { clsx } from 'clsx';
import type { ComponentProps } from 'react';

import styles from './button.module.css';

interface ButtonProps extends ComponentProps<'button'> {
  size?: 'small' | 'medium';
  isLoading?: boolean;
}

export function Button({ size = 'medium', isLoading, className, ...props }: ButtonProps) {
  return (
    <button
      className={clsx(styles.button, styles[size], isLoading && styles.loading, className)}
      aria-busy={isLoading}
      disabled={isLoading || props.disabled}
      {...props}
    />
  );
}
";

const TERMINAL_OUTPUT: &str = "\x1b[32m~/projects/web-app\x1b[0m \x1b[36mfeature/css-modules\x1b[0m\n\
\x1b[34m❯\x1b[0m pnpm test button\n\n \
\x1b[32m✓\x1b[0m packages/ui/src/button.test.tsx \x1b[2m(8 tests) 312ms\x1b[0m\n   \
\x1b[32m✓\x1b[0m shows the medium size by default\n   \
\x1b[32m✓\x1b[0m is disabled while it loads\n\n \
\x1b[2mTest Files\x1b[0m  \x1b[32m1 passed\x1b[0m (1)\n      \
\x1b[2mTests\x1b[0m  \x1b[32m8 passed\x1b[0m (8)\n\n\
\x1b[32m~/projects/web-app\x1b[0m \x1b[36mfeature/css-modules\x1b[0m\n\
\x1b[34m❯\x1b[0m ";

async fn open_web_app(cx: &mut TestAppContext) -> (Project, Arc<FakeFs>) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        assets::Assets
            .load_fonts(cx)
            .expect("the bundled fonts load")
    });
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    cx.update(|cx| {
        diagnostics::init(cx);
        language_tools::init(cx);
        search_everywhere::init(cx);
        languages::init(
            app_state.languages.clone(),
            app_state.fs.clone(),
            node_runtime::NodeRuntime::unavailable(),
            cx,
        );
        let themes = theme::ThemeRegistry::global(cx);
        let theme = assets::Assets
            .load("themes/eva/eva.json")
            .expect("the asset source answers")
            .expect("the theme is bundled");
        theme_settings::load_user_theme(&themes, &theme).expect("the theme parses");
        theme_settings::reload_theme(cx);
        app_state.languages.set_theme(cx.theme().clone());
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                let terminal = settings.terminal.get_or_insert_default();
                terminal.project.shell = Some(settings::Shell::Program("/bin/cat".into()));
                terminal.blinking = Some(settings::TerminalBlink::Off);
                settings.editor.cursor_blink = Some(false);
                settings
                    .project
                    .all_languages
                    .defaults
                    .enable_language_server = Some(false);
                settings
                    .project_panel
                    .get_or_insert_default()
                    .auto_reveal_entries = Some(true);
            });
        });
    });
    insert_web_app(cx, &fs).await;
    let project = open_root(cx, app_state).await;
    (project, fs)
}

async fn insert_web_app(cx: &mut TestAppContext, fs: &Arc<FakeFs>) {
    let readme = "# web-app\n";
    let manifest = "{\n  \"name\": \"web-app\"\n}\n";
    fs.insert_tree(
        ROOT,
        json!({
            ".git": {},
            ".agents": { "skills": { "css-best-practices": {
                "references": { "variables.md": "# Variables\n\n- `--spacing`\n- `--radius`\n" },
                "SKILL.md": SKILL,
            } } },
            ".github": { "ci.yml": "" },
            ".husky": { "pre-commit": "" },
            ".idea": { "workspace.xml": "" },
            ".nx": { "cache": "" },
            "apps": { "web.ts": "" },
            "config": { "base.json": "" },
            "docs": { "index.md": "" },
            "e2e": { "login.ts": "" },
            "http-servers": { "api.ts": "" },
            "packages": {
                "css-config": { "index.css": "" },
                "ui": {
                    "src": {
                        "button.tsx": BUTTON,
                        "button.module.css": ".button {\n  display: inline-flex;\n}\n\n.loading {\n  opacity: 0.6;\n}\n",
                        "button.test.tsx": "test('shows the medium size by default', () => {});\n",
                    },
                    "package.json": "{\n  \"name\": \"ui\"\n}\n",
                },
            },
            "scripts": { "release.sh": "" },
            "tools": { "lint.ts": "" },
            ".dockerignore": "node_modules\n",
            ".editorconfig": "root = true\n",
            ".env": "PORT=3000\n",
            ".gitignore": ".env\n.idea\n.nx\n",
            ".prettierrc.js": "module.exports = {};\n",
            "AGENTS.md": "# Agents\n",
            "package.json": manifest,
            "pnpm-workspace.yaml": "packages:\n  - packages/*\n",
            "README.md": readme,
            "tsconfig.json": "{}\n",
        }),
    )
    .await;

    let changed = [
        "packages/ui/src/button.tsx",
        "packages/ui/src/button.module.css",
        "packages/ui/src/button.test.tsx",
        ".agents/skills/css-best-practices/references/variables.md",
    ];
    let mut head = Vec::new();
    for file in fs.files() {
        let Ok(relative) = file.strip_prefix(ROOT) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        if relative.starts_with(".git/")
            || changed.contains(&relative.as_str())
            || [".env", ".idea/workspace.xml", ".nx/cache"].contains(&relative.as_str())
        {
            continue;
        }
        let contents = fs.load(&file).await.expect("the file was inserted");
        head.push((relative, contents));
    }
    head.push((changed[0].into(), BUTTON_BEFORE.into()));
    head.push((changed[1].into(), ".button {\n  display: flex;\n}\n".into()));
    head.push((changed[3].into(), "# Variables\n\n- `--gap`\n".into()));
    head.push((
        "packages/ui/src/old-button.css".into(),
        ".old {\n}\n".repeat(18),
    ));
    let head = head
        .iter()
        .map(|(path, contents)| (path.as_str(), contents.clone()))
        .collect::<Vec<_>>();

    let dot_git = Path::new(ROOT).join(".git");
    let branch = "feature/css-modules";
    fs.set_head_and_index_for_repo(&dot_git, &head);
    fs.insert_branches(&dot_git, &["main", branch, "origin/feature/css-modules"]);
    fs.set_branch_name(&dot_git, Some(branch));
    fs.set_remote_for_repo(&dot_git, "origin", "https://example.com/web-app.git");
    fs.set_upstream_for_repo(
        &dot_git,
        branch,
        "origin/feature/css-modules",
        UpstreamTracking::Tracked(UpstreamTrackingStatus {
            ahead: 1,
            behind: 2,
        }),
    );
    cx.run_until_parked();
}

async fn open_root(cx: &mut TestAppContext, app_state: Arc<AppState>) -> Project {
    cx.update(|cx| {
        open_paths(
            &[PathBuf::from(ROOT)],
            app_state.clone(),
            OpenOptions::default(),
            cx,
        )
    })
    .await
    .expect("the project opens");
    cx.run_until_parked();
    let window = cx.update(|cx| {
        cx.windows()[0]
            .downcast::<MultiWorkspace>()
            .expect("a project window")
    });
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is alive");
    let cx = VisualTestContext::from_window(window.into(), cx);
    Project { workspace, cx }
}

async fn open_file(project: &mut Project, relative: &str, line: u32) {
    let open = project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.open_abs_path(
                Path::new(ROOT).join(relative),
                OpenOptions::default(),
                window,
                cx,
            )
        });
    let item = open.await.expect("the file opens");
    if let Some(editor) = item.downcast::<editor::Editor>() {
        editor.update_in(&mut project.cx, |editor, window, cx| {
            let position = language::Point::new(line - 1, 0);
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([position..position])
            });
        });
    }
    settle(project);
}

fn write_to_terminal(project: &mut Project) {
    let terminal = project.workspace.update(&mut project.cx, |workspace, cx| {
        let panel = workspace
            .panel::<terminal_view::terminal_panel::TerminalPanel>(cx)
            .expect("the terminal panel is loaded");
        let item = panel
            .read(cx)
            .panes()
            .into_iter()
            .find_map(|pane| pane.read(cx).active_item())
            .expect("the panel opened a terminal");
        let view = item
            .downcast::<terminal_view::TerminalView>()
            .expect("the item is a terminal");
        view.read(cx).terminal().clone()
    });
    terminal.update(&mut project.cx, |terminal, cx| {
        terminal.write_output(TERMINAL_OUTPUT.as_bytes(), cx)
    });
    settle(project);
}

/// A soft blue-grey gradient, like the one behind the glass in the design pictures.
async fn set_gradient_picture(project: &mut Project, fs: &FakeFs) {
    let picture = image::RgbaImage::from_fn(567, 355, |x, y| {
        let (x, y) = (x as f32 / 566., y as f32 / 354.);
        let glow =
            |center_x: f32, center_y: f32| (1. - (x - center_x).hypot(y - center_y) * 1.6).max(0.);
        let (low_left, top_right) = (glow(0.1, 0.8), glow(0.85, 0.));
        let channel = |base: f32, low: f32, top: f32| {
            (base + low * low_left + top * top_right).min(255.) as u8
        };
        image::Rgba([
            channel(38., 55., 55.),
            channel(46., 66., 40.),
            channel(62., 88., 62.),
            255,
        ])
    });
    let mut encoded = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut encoded, image::ImageFormat::Png)
        .expect("the picture encodes");
    let path = Path::new(PICTURE_DIRECTORY).join("gradient.png");
    fs.insert_tree(PICTURE_DIRECTORY, json!({})).await;
    fs.insert_file(&path, encoded.into_inner()).await;
    project.cx.update(|_, cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.background_image =
                    Some(settings::BackgroundImageSettingsContent {
                        editor_and_tools: Some(settings::BackgroundImageLayerContent {
                            path: Some(path.to_string_lossy().into_owned()),
                            opacity: Some(settings::BackgroundImageOpacity(
                                PICTURE_OPACITY_PERCENT,
                            )),
                            ..Default::default()
                        }),
                        empty_frame: None,
                    });
            });
        });
    });
    settle(project);
}

fn save(cx: &mut VisualTestContext, name: &str) {
    let image = cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window
            .render_to_image()
            .expect("the headless renderer captures the window")
    });
    assert_eq!(image.dimensions(), (2268, 1418), "{name}");
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-pictures");
    std::fs::create_dir_all(&directory).expect("the output directory is created");
    image
        .save(directory.join(format!("{name}.png")))
        .expect("the image is saved");
}

#[test]
fn draws_the_windows_of_the_design_pictures() {
    run_design_test_with_renderer(gpui_platform::current_headless_renderer, async |cx| {
        let (mut project, fs) = open_web_app(cx).await;
        let first = project.workspace.clone();
        fs.insert_tree(WORKTREE_ROOT, json!({ "README.md": "# web-app\n" }))
            .await;
        let worktree =
            project::Project::test(fs.clone(), [Path::new(WORKTREE_ROOT)], &mut project.cx).await;
        multi_workspace(&mut project).update_in(&mut project.cx, |multi_workspace, window, cx| {
            multi_workspace.test_add_workspace(worktree, window, cx);
        });
        activate(&mut project, &first);
        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                ..DEFAULT_CONFIGURATION
            },
        );
        set_gradient_picture(&mut project, &fs).await;

        focus_panel::<project_panel::ProjectPanel>(&mut project);
        for (file, line) in [
            (".agents/skills/css-best-practices/SKILL.md", 13),
            ("packages/ui/src/button.tsx", 14),
            ("packages/ui/src/button.module.css", 1),
            ("packages/ui/package.json", 1),
            (".agents/skills/css-best-practices/SKILL.md", 13),
        ] {
            open_file(&mut project, file, line).await;
        }
        leave(&mut project);
        settle(&mut project);
        save(&mut project.cx, "editor");

        open_file(&mut project, "packages/ui/src/button.tsx", 14).await;
        focus_panel::<terminal_view::terminal_panel::TerminalPanel>(&mut project);
        settle(&mut project);
        write_to_terminal(&mut project);
        focus_panel::<git_ui::changes_panel::ChangesPanel>(&mut project);
        settle(&mut project);
        leave(&mut project);
        settle(&mut project);
        save(&mut project.cx, "editor-panels");

        let code_window = project.cx.update(|window, _| window.window_handle());
        let agents_window = TestAppContext::update(&mut project.cx, |cx| {
            agents_window::test_support::open_with_conversation(code_window, cx)
        })
        .expect("the agents window opens");
        let mut agents = VisualTestContext::from_window(agents_window, &project.cx);
        agents.simulate_resize(WINDOW);
        agents.simulate_scale_factor_change(DEFAULT_CONFIGURATION.scale);
        for _ in 0..=FRAMES_UNTIL_A_MENU_TAKES_FOCUS {
            agents.run_until_parked();
            agents.executor().advance_clock(SETTLE);
            agents.run_until_parked();
            agents.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
        save(&mut agents, "agents-window");
    });
}

fn save_search(project: &mut Project, name: &str) {
    for _ in 0..FRAMES_UNTIL_A_MENU_TAKES_FOCUS {
        project.cx.run_until_parked();
        project.cx.executor().advance_clock(SETTLE);
        project.cx.run_until_parked();
        project.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
    let image = project.cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window
            .render_to_image()
            .expect("the headless renderer captures the window")
    });
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-pictures");
    std::fs::create_dir_all(&directory).expect("the output directory is created");
    image
        .save(directory.join(format!("{name}.png")))
        .expect("the image is saved");
    let surface = project
        .cx
        .debug_bounds("picker_shell_surface")
        .expect("search everywhere is open");
    let scale = DEFAULT_CONFIGURATION.scale;
    let pixels = |value: Pixels| (f32::from(value) * scale).round() as u32;
    image::imageops::crop_imm(
        &image,
        pixels(surface.left()),
        pixels(surface.top()),
        pixels(surface.size.width),
        pixels(surface.size.height),
    )
    .to_image()
    .save(directory.join(format!("{name}-crop.png")))
    .expect("the crop is saved");
}

fn search_everywhere_of(
    project: &mut Project,
    query: &str,
    tab: zed_actions::search_everywhere::Tab,
) {
    project.cx.dispatch_action(menu::Cancel);
    settle(project);
    project
        .cx
        .dispatch_action(zed_actions::search_everywhere::Toggle { tab: Some(tab) });
    settle(project);
    project.cx.simulate_input(query);
    settle(project);
}

fn toggle_preview(project: &mut Project) {
    project.cx.update(|window, cx| {
        let action = cx
            .build_action("picker::TogglePreview", None)
            .expect("the picker registers the action");
        window.dispatch_action(action, cx);
    });
    settle(project);
}

#[test]
fn draws_the_windows_of_the_design_pictures_with_search() {
    use zed_actions::search_everywhere::Tab;

    run_design_test_with_renderer(gpui_platform::current_headless_renderer, async |cx| {
        let (mut project, fs) = open_web_app(cx).await;
        for file in [
            "packages/ui/src/button.tsx",
            "packages/ui/src/button.module.css",
            "packages/ui/src/button.test.tsx",
            "packages/ui/src/icon-button.tsx",
        ] {
            fs.insert_file(Path::new(ROOT).join(file), Vec::new()).await;
        }
        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                ..DEFAULT_CONFIGURATION
            },
        );
        set_gradient_picture(&mut project, &fs).await;

        search_everywhere_of(&mut project, "button", Tab::All);
        save_search(&mut project, "search-results");
        search_everywhere_of(&mut project, "", Tab::All);
        save_search(&mut project, "search-recent");
        search_everywhere_of(&mut project, "qqqqqq", Tab::All);
        save_search(&mut project, "search-nothing");
        search_everywhere_of(&mut project, "toggle", Tab::Actions);
        save_search(&mut project, "search-actions");
        search_everywhere_of(&mut project, "css", Tab::Text);
        save_search(&mut project, "search-text");

        search_everywhere_of(&mut project, "button", Tab::Files);
        toggle_preview(&mut project);
        save_search(&mut project, "search-preview");
        toggle_preview(&mut project);

        apply(
            &mut project,
            Configuration {
                window: size(px(500.), px(600.)),
                ..DEFAULT_CONFIGURATION
            },
        );
        search_everywhere_of(&mut project, "button", Tab::All);
        save_search(&mut project, "search-narrow");

        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                ..DEFAULT_CONFIGURATION
            },
        );
        project.cx.update(|_, cx| {
            let themes = theme::ThemeRegistry::global(cx);
            let theme = assets::Assets
                .load("themes/one/one.json")
                .expect("the asset source answers")
                .expect("the theme is bundled");
            theme_settings::load_user_theme(&themes, &theme).expect("the theme parses");
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.theme.theme = Some(settings::ThemeSelection::Static(
                        settings::ThemeName("One Light".into()),
                    ));
                });
            });
            theme_settings::reload_theme(cx);
        });
        search_everywhere_of(&mut project, "button", Tab::All);
        save_search(&mut project, "search-light");
    });
}
