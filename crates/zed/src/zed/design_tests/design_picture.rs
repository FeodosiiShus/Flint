//! Draws the code window and the Agents window in the state of the design pictures, for
//! `script/design-picture`.

use std::path::PathBuf;

use fs::Fs as _;
use git::repository::UpstreamTracking;
use git::repository::UpstreamTrackingStatus;
use ui::ActiveTheme as _;
use workspace::{AppState, OpenOptions, open_paths};

use super::*;

mod parts;

const WINDOW: Size<Pixels> = Size {
    width: px(1512.),
    height: px(945.),
};
/// The pictures are 2268 × 1418: the window at this scale, so that the 40 px title row of the
/// design is 60 pixels of the picture.
const SCALE: f32 = 1.5;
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
        markdown_preview::init(cx);
        for keymap in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            cx.bind_keys(
                settings::KeymapFile::load_asset_allow_partial_failure(keymap, cx)
                    .expect("the shipped keymap loads"),
            );
        }
        languages::init(
            app_state.languages.clone(),
            app_state.fs.clone(),
            node_runtime::NodeRuntime::unavailable(),
            cx,
        );
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.set_default_settings(&settings::default_settings(), cx)
        })
        .expect("the shipped settings parse");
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

fn numbered(prefix: &str, lines: usize) -> String {
    (1..=lines)
        .map(|line| format!("{prefix} {line}\n"))
        .collect()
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
                        "button.module.css": numbered(".new", 18),
                        "button.test.tsx": numbered("// test", 41),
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
    head.push((changed[1].into(), numbered(".old", 4)));
    head.push((
        changed[3].into(),
        "# Variables\n\n- `--gap`\n- `--corner`\n".into(),
    ));
    head.push((
        "packages/ui/src/old-button.css".into(),
        numbered(".gone", 37),
    ));
    let head = head
        .iter()
        .map(|(path, contents)| (path.as_str(), contents.clone()))
        .collect::<Vec<_>>();

    let dot_git = Path::new(ROOT).join(".git");
    let branch = "feature/css-modules";
    // The new test file is staged, so it counts as added with its lines.
    fs.set_head_for_repo(&dot_git, &head, "0000000");
    let mut index = head.clone();
    let test_file = numbered("// test", 41);
    index.push((changed[2], test_file));
    fs.set_index_for_repo(&dot_git, &index);
    // The counts of the picture.
    for (path, added, deleted) in [
        (changed[0], 12, 3),
        (changed[1], 18, 4),
        (changed[2], 41, 0),
        (changed[3], 2, 2),
        ("packages/ui/src/old-button.css", 0, 37),
    ] {
        fs.set_diff_stat_for_repo(&dot_git, path, added, deleted);
    }
    fs.insert_branches(
        &dot_git,
        &[
            "main",
            "refs/heads/feature/css-modules",
            "origin/feature/css-modules",
        ],
    );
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

/// Two errors and a warning in the file that is open beside the bottom side.
fn report_problems(project: &mut Project) {
    let uri = lsp::Uri::from_file_path(Path::new(ROOT).join("packages/ui/src/button.tsx"))
        .expect("the path is absolute");
    let diagnostics = [
        (6, lsp::DiagnosticSeverity::ERROR),
        (13, lsp::DiagnosticSeverity::ERROR),
        (15, lsp::DiagnosticSeverity::WARNING),
    ]
    .into_iter()
    .map(|(line, severity)| lsp::Diagnostic {
        range: lsp::Range::new(lsp::Position::new(line, 6), lsp::Position::new(line, 10)),
        severity: Some(severity),
        message: lsp::DiagnosticMessage::from("a problem of the design picture"),
        ..Default::default()
    })
    .collect();
    let lsp_store = project.workspace.read_with(&project.cx, |workspace, cx| {
        workspace.project().read(cx).lsp_store()
    });
    lsp_store.update(&mut project.cx, |lsp_store, cx| {
        lsp_store
            .update_diagnostics(
                lsp::LanguageServerId(0),
                lsp::PublishDiagnosticsParams {
                    uri,
                    diagnostics,
                    version: None,
                },
                None,
                language::DiagnosticSourceKind::Pushed,
                &[],
                cx,
            )
            .expect("the diagnostics are taken");
    });
    settle(project);
}

/// Opens a file the way a single click does: in the tab that the next one takes over.
async fn preview_file(project: &mut Project, relative: &str) {
    let open = project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            let path = workspace
                .project()
                .read(cx)
                .find_project_path(Path::new(ROOT).join(relative), cx)
                .expect("the file is in the project");
            workspace.open_path_preview(path, None, true, true, true, window, cx)
        });
    open.await.expect("the file opens");
    settle(project);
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
            editor.unfold_all(&editor::actions::UnfoldAll, window, cx);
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
            .pane()
            .and_then(|pane| pane.read(cx).active_item())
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

fn output_directory() -> PathBuf {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-pictures");
    std::fs::create_dir_all(&directory).expect("the output directory is created");
    directory
}

/// The design picture `name`, from the checkout or else as `script/design-picture` fetched it
/// from the branch that holds the design. Without it there is nothing to compare with.
fn design(folder: &str, name: &str) -> Option<image::RgbaImage> {
    let file = format!("{name}.webp");
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(folder)
        .join("design")
        .join(&file);
    [checkout, output_directory().join("design").join(&file)]
        .iter()
        .find(|path| path.exists())
        .map(|path| image::open(path).expect("the picture decodes").to_rgba8())
}

/// Left, top, width and height in pixels of a picture.
type Region = (u32, u32, u32, u32);

const SEPARATOR: image::Rgba<u8> = image::Rgba([255, 0, 200, 255]);
const GAP: u32 = 12;

fn crop(image: &image::RgbaImage, (x, y, width, height): Region) -> image::RgbaImage {
    image::imageops::crop_imm(image, x, y, width, height).to_image()
}

fn doubled(image: &image::RgbaImage) -> image::RgbaImage {
    image::imageops::resize(
        image,
        image.width() * 2,
        image.height() * 2,
        image::imageops::FilterType::Nearest,
    )
}

/// The design left of the window, or above it when the two don't fit side by side.
fn pair(design: &image::RgbaImage, window: &image::RgbaImage, limit: u32) -> image::RgbaImage {
    let beside = design.width() + GAP + window.width() <= limit;
    let (width, height) = if beside {
        (
            design.width() + GAP + window.width(),
            design.height().max(window.height()),
        )
    } else {
        (
            design.width().max(window.width()),
            design.height() + GAP + window.height(),
        )
    };
    let mut pair = image::RgbaImage::from_pixel(width, height, SEPARATOR);
    image::imageops::replace(&mut pair, design, 0, 0);
    let (x, y) = if beside {
        (design.width() + GAP, 0)
    } else {
        (0, design.height() + GAP)
    };
    image::imageops::replace(&mut pair, window, x.into(), y.into());
    pair
}

fn stacked(parts: &[image::RgbaImage], name: &str) {
    let width = parts.iter().map(|part| part.width()).max().unwrap_or(1);
    let height = parts
        .iter()
        .map(|part| part.height() + 3 * GAP)
        .sum::<u32>();
    let mut sheet = image::RgbaImage::from_pixel(width, height, SEPARATOR);
    let mut top = 0;
    for part in parts {
        image::imageops::replace(&mut sheet, part, 0, top);
        top += i64::from(part.height() + 3 * GAP);
    }
    sheet
        .save(output_directory().join(format!("{name}.png")))
        .expect("the comparison is saved");
}

/// `compare-<name>.png`: the design left of the window, then the named places twice as large.
fn compare(folder: &str, name: &str, window: &image::RgbaImage, places: &[Region]) {
    let Some(design) = design(folder, name) else {
        eprintln!("no design picture {name}, so nothing to compare");
        return;
    };
    let limit = 2 * window.width() + GAP;
    let mut parts = vec![pair(&design, window, limit)];
    parts.extend(places.iter().map(|&place| {
        pair(
            &doubled(&crop(&design, place)),
            &doubled(&crop(window, place)),
            limit,
        )
    }));
    stacked(&parts, &format!("compare-{name}"));
}

/// `compare-<name>.png` for a sheet of parts: each part above or beside the same place of the
/// window, both twice as large. A part is the region in the sheet, the window and where its
/// region starts there.
fn compare_parts(folder: &str, name: &str, parts: &[(Region, &image::RgbaImage, (u32, u32))]) {
    let Some(sheet) = design(folder, name) else {
        eprintln!("no design picture {name}, so nothing to compare");
        return;
    };
    let parts = parts
        .iter()
        .map(|&(place, window, (x, y))| {
            pair(
                &doubled(&crop(&sheet, place)),
                &doubled(&crop(window, (x, y, place.2, place.3))),
                2 * sheet.width() + GAP,
            )
        })
        .collect::<Vec<_>>();
    stacked(&parts, &format!("compare-{name}"));
}

const TITLE_ROW: Region = (0, 0, 2268, 60);
const SIDEBAR: Region = (0, 60, 390, 1358);
const FILE_TABS: Region = (390, 60, 1134, 80);

fn settle_agents(agents: &mut VisualTestContext) {
    for _ in 0..=FRAMES_UNTIL_A_MENU_TAKES_FOCUS {
        agents.run_until_parked();
        agents.executor().advance_clock(SETTLE);
        agents.run_until_parked();
        agents.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

fn save(cx: &mut VisualTestContext, name: &str) -> image::RgbaImage {
    let image = cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window
            .render_to_image()
            .expect("the headless renderer captures the window")
    });
    assert_eq!(image.dimensions(), (2268, 1418), "{name}");
    image
        .save(output_directory().join(format!("{name}.png")))
        .expect("the image is saved");
    image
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
        let worktree = multi_workspace(&mut project)
            .update_in(&mut project.cx, |multi_workspace, window, cx| {
                multi_workspace.test_add_workspace(worktree, window, cx)
            });
        settle(&mut project);
        let agent = add_terminal_tab(&mut project, &worktree);
        simulate_terminal_command(&mut project, &agent, "omp", "π ⠙ Fix login");
        activate(&mut project, &first);
        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                scale: SCALE,
                ..DEFAULT_CONFIGURATION
            },
        );
        set_gradient_picture(&mut project, &fs).await;

        focus_panel::<project_panel::ProjectPanel>(&mut project);
        for (file, line) in [
            (".agents/skills/css-best-practices/SKILL.md", 13),
            ("packages/ui/src/button.tsx", 14),
            ("packages/ui/src/button.module.css", 1),
        ] {
            open_file(&mut project, file, line).await;
        }
        preview_file(&mut project, "packages/ui/package.json").await;
        open_file(
            &mut project,
            ".agents/skills/css-best-practices/SKILL.md",
            13,
        )
        .await;
        project
            .cx
            .dispatch_action(editor::actions::LayoutEditorOnly);
        report_problems(&mut project);
        // Opening the files under `src` unfolded it; the design shows it closed.
        project
            .cx
            .simulate_click(gpui::point(px(100.), px(514.)), gpui::Modifiers::default());
        settle(&mut project);
        open_file(
            &mut project,
            ".agents/skills/css-best-practices/SKILL.md",
            13,
        )
        .await;
        leave(&mut project);
        settle(&mut project);
        let editor = save(&mut project.cx, "editor");
        compare(
            "workspace",
            "editor",
            &editor,
            &[TITLE_ROW, SIDEBAR, FILE_TABS, (0, 1298, 1134, 120)],
        );

        preview_file(&mut project, "packages/ui/package.json").await;
        project
            .cx
            .dispatch_action(workspace::CloseActiveItem::default());
        for (file, line) in [
            ("packages/ui/src/button.module.css", 1),
            ("packages/ui/src/button.test.tsx", 1),
            ("packages/ui/src/button.tsx", 14),
        ] {
            open_file(&mut project, file, line).await;
        }
        focus_panel::<terminal_view::terminal_panel::TerminalPanel>(&mut project);
        settle(&mut project);
        write_to_terminal(&mut project);
        focus_panel::<git_ui::changes_panel::ChangesPanel>(&mut project);
        settle(&mut project);
        leave(&mut project);
        settle(&mut project);
        let panels = save(&mut project.cx, "editor-panels");
        compare(
            "workspace",
            "editor-panels",
            &panels,
            &[TITLE_ROW, SIDEBAR, FILE_TABS, (390, 955, 1134, 463)],
        );
        compare_parts(
            "workspace",
            "editor-parts",
            &[
                // Title row: its left and its right end.
                ((453, 164, 600, 60), &editor, (0, 0)),
                ((1308, 164, 400, 60), &editor, (1868, 0)),
                // Left tool windows, rows of the tree, file tabs.
                ((453, 691, 390, 75), &editor, (0, 104)),
                ((453, 896, 390, 211), &editor, (0, 190)),
                ((453, 1188, 1255, 80), &editor, (390, 60)),
                // Button for the bottom side, tabs of the bottom side.
                ((1227, 1473, 390, 70), &panels, (0, 1346)),
                ((453, 1733, 1255, 57), &panels, (390, 959)),
            ],
        );

        let code_window = project.cx.update(|window, _| window.window_handle());
        let agents_window = TestAppContext::update(&mut project.cx, |cx| {
            agents_window::test_support::open_design_conversation(code_window, cx)
        })
        .expect("the agents window opens");
        let mut agents = VisualTestContext::from_window(agents_window, &project.cx);
        agents.simulate_resize(WINDOW);
        agents.simulate_scale_factor_change(SCALE);
        settle_agents(&mut agents);
        let conversation = save(&mut agents, "agents-window");
        compare(
            "agents_window",
            "conversation",
            &conversation,
            &[
                TITLE_ROW,
                (0, 60, 390, 620),
                (749, 1170, 1150, 234),
                (0, 1340, 390, 78),
            ],
        );
        compare_parts(
            "agents_window",
            "message-field",
            &[((438, 819, 1152, 175), &conversation, (749, 1176))],
        );
        compare_parts(
            "agents_window",
            "steps",
            &[((450, 160, 700, 40), &conversation, (765, 235))],
        );

        agents.dispatch_action(agents_window::NewSession);
        settle_agents(&mut agents);
        let start_page = save(&mut agents, "agents-start-page");
        compare(
            "agents_window",
            "start-page",
            &start_page,
            &[TITLE_ROW, (0, 60, 390, 620), (749, 500, 1150, 360)],
        );
    });
}

fn save_window(project: &mut Project, name: &str) -> image::RgbaImage {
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
    image
}

fn save_search(project: &mut Project, name: &str) {
    let image = save_window(project, name);
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/design-pictures");
    let surface = project
        .cx
        .debug_bounds("picker_shell_surface")
        .expect("search everywhere is open");
    let scale = SCALE;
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
        // Empty files, so that a query matches names only, as in the design.
        let components = [
            "packages/ui/src/button.tsx",
            "packages/ui/src/button.module.css",
            "packages/ui/src/button.test.tsx",
            "packages/ui/src/icon-button.tsx",
        ];
        for file in components {
            fs.insert_file(Path::new(ROOT).join(file), Vec::new()).await;
        }
        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                scale: SCALE,
                ..DEFAULT_CONFIGURATION
            },
        );
        set_gradient_picture(&mut project, &fs).await;

        search_everywhere_of(&mut project, "button", Tab::All);
        save_search(&mut project, "search-results");
        project.cx.dispatch_action(menu::Cancel);
        for file in components {
            open_file(&mut project, file, 1).await;
        }
        search_everywhere_of(&mut project, "", Tab::All);
        save_search(&mut project, "search-recent");
        search_everywhere_of(&mut project, "qqqqqq", Tab::All);
        save_search(&mut project, "search-nothing");
        search_everywhere_of(&mut project, "toggle", Tab::Actions);
        save_search(&mut project, "search-actions");
        search_everywhere_of(&mut project, "css", Tab::Text);
        save_search(&mut project, "search-text");

        fs.insert_file(
            Path::new(ROOT).join("packages/ui/src/button.tsx"),
            BUTTON.into(),
        )
        .await;
        settle(&mut project);
        search_everywhere_of(&mut project, "button", Tab::All);
        save_search(&mut project, "search-sections");

        project.cx.dispatch_action(menu::Cancel);
        settle(&mut project);
        focus_panel::<search_everywhere::SearchPanel>(&mut project);
        project.cx.simulate_input("button");
        save_window(&mut project, "search-panel");
        focus_panel::<search_everywhere::SearchPanel>(&mut project);
        project.cx.dispatch_action(menu::Cancel);

        search_everywhere_of(&mut project, "button", Tab::Files);
        toggle_preview(&mut project);
        save_search(&mut project, "search-preview");
        toggle_preview(&mut project);

        apply(
            &mut project,
            Configuration {
                window: size(px(500.), px(600.)),
                scale: SCALE,
                ..DEFAULT_CONFIGURATION
            },
        );
        search_everywhere_of(&mut project, "button", Tab::All);
        save_search(&mut project, "search-narrow");

        apply(
            &mut project,
            Configuration {
                window: WINDOW,
                scale: SCALE,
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
