//! Opens every kind of floating surface the app has, in the configurations a Mac runs it in,
//! and checks each frame against the UI standard.

use std::path::{Path, PathBuf};

use git_ui::branch_operations::{BranchContext, BranchNotice, push_dialog::PushDialog};
use gpui::{
    AppContext as _, BorrowAppContext as _, Entity, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, px,
};
use notifications::status_toast::StatusToast;
use serde_json::json;
use settings::{SettingsStore, UiDensity};
use ui::standard_conformance::assert_follows_the_ui_standard;
use ui::{BALLOON_METRICS, DialogWidth, POPUP_MAX_CONTENT_WIDTH, SurfaceKind};
use util::path;
use workspace::notifications::{NotificationId, simple_message_notification::MessageNotification};
use workspace::{MultiWorkspace, OpenOptions, Panel as _, Workspace, open_paths};

use super::tests::init_test;

/// (ui font size, scale factor, density): IntelliJ's 13 px on a non-Retina display, Flint's
/// default on Retina, and a large compact UI on Retina.
const CONFIGURATIONS: [(f32, f32, UiDensity); 3] = [
    (13., 1., UiDensity::Default),
    (15., 2., UiDensity::Default),
    (20., 2., UiDensity::Compact),
];

const LONG_BRANCH: &str = "QA-10-Zod-CP-UI-API-with-a-branch-name-long-enough-to-wrap-and-elide";

struct Notices;

struct Project {
    workspace: Entity<Workspace>,
    cx: VisualTestContext,
}

async fn open_project(cx: &mut TestAppContext) -> Project {
    let app_state = init_test(cx);
    let root = path!("/ui-standard");
    let fs = app_state.fs.as_fake();
    fs.insert_tree(
        root,
        json!({
            ".git": {},
            "src": { "main.rs": "fn main() {}\n", "lib.rs": "pub fn lib() {}\n" },
        }),
    )
    .await;
    let dot_git = Path::new(root).join(".git");
    fs.insert_branches(
        &dot_git,
        &[
            "main",
            LONG_BRANCH,
            "origin/main",
            &format!("origin/{LONG_BRANCH}"),
        ],
    );
    fs.set_branch_name(&dot_git, Some(LONG_BRANCH));
    fs.set_remote_for_repo(&dot_git, "origin", "https://example.com/repo.git");
    cx.run_until_parked();

    cx.update(|cx| {
        open_paths(
            &[PathBuf::from(root)],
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
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    for file in ["src/main.rs", "src/lib.rs"] {
        let open = workspace.update_in(&mut visual_cx, |workspace, window, cx| {
            workspace.open_abs_path(
                Path::new(root).join(file),
                OpenOptions::default(),
                window,
                cx,
            )
        });
        open.await.expect("the file opens");
    }
    visual_cx.run_until_parked();
    Project {
        workspace,
        cx: visual_cx,
    }
}

fn configure(project: &mut Project, ui_font_size: f32, scale: f32, density: UiDensity) {
    project.cx.update(|_, cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.ui_font_size = Some(ui_font_size.into());
                settings.theme.ui_density = Some(density);
                settings.workspace.use_system_prompts = Some(false);
            });
        });
    });
    project.cx.simulate_scale_factor_change(scale);
    project.cx.run_until_parked();
}

fn close_everything(project: &mut Project) {
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.hide_modal(window, cx);
            workspace.clear_all_notifications(cx);
        });
    project.cx.run_until_parked();
}

fn test_background_image() -> std::sync::Arc<gpui::RenderImage> {
    let mut pixels = image::RgbaImage::new(4, 4);
    for y in 0..4 {
        for x in 0..4 {
            pixels.put_pixel(
                x,
                y,
                image::Rgba([
                    0x20 + x as u8 * 0x30,
                    0x30 + y as u8 * 0x30,
                    0xf0 - x as u8 * 0x20 - y as u8 * 0x10,
                    0xff,
                ]),
            );
        }
    }
    std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)]))
}

fn expected_background_image_bounds(
    viewport: gpui::Size<gpui::Pixels>,
    scale: f32,
) -> gpui::Bounds<gpui::ScaledPixels> {
    let area = gpui::Bounds::new(gpui::point(px(0.), px(0.)), viewport);
    let rects = ui::background_image_rects(
        area,
        area,
        gpui::size(gpui::DevicePixels(4), gpui::DevicePixels(4)),
        scale,
        ui::BackgroundImageMode::Scale,
        ui::BackgroundImageAlignment::Center,
    );
    rects[0].scale(scale)
}

fn assert_background_image_placement(
    sprites: &[gpui::PolychromeSprite],
    layer: &gpui::PolychromeSprite,
    viewport: gpui::Size<gpui::Pixels>,
    scale: f32,
) {
    let expected_bounds = expected_background_image_bounds(viewport, scale);
    assert_eq!(
        layer.bounds, expected_bounds,
        "the bar paints the whole scaled image under its clip"
    );
    assert_eq!(
        layer.tile.bounds.size,
        gpui::size(gpui::DevicePixels(4), gpui::DevicePixels(4)),
        "the bar samples all 4x4 opaque source pixels for Scale"
    );
    let full_tile = layer.tile.bounds;
    let mut layers = 0;
    for sprite in sprites.iter().filter(|sprite| {
        sprite.tile.texture_id == layer.tile.texture_id && sprite.tile.tile_id == layer.tile.tile_id
    }) {
        layers += 1;
        assert_eq!(
            sprite.bounds, expected_bounds,
            "Project, the editor and the bars paint one full Scale image rect"
        );
        assert_eq!(
            sprite.tile.bounds, full_tile,
            "Project, the editor and the bars sample the complete 4x4 source tile"
        );
        assert!(
            sprite.content_mask.bounds.intersects(&expected_bounds),
            "a background image layer stays clipped inside its element bounds"
        );
    }
    assert!(
        layers >= 2,
        "the background image is painted by more than one layer"
    );
}

fn repository_context(project: &mut Project) -> BranchContext {
    let repository = project
        .workspace
        .read_with(&project.cx, |workspace, cx| {
            workspace.project().read(cx).active_repository(cx)
        })
        .expect("the project has a repository");
    BranchContext::new(project.workspace.downgrade(), repository)
}

#[track_caller]
fn bounds_of(project: &mut Project, selector: &'static str) -> gpui::Bounds<gpui::Pixels> {
    project
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

#[gpui::test]
async fn every_surface_of_the_app_follows_the_ui_standard(cx: &mut TestAppContext) {
    let mut project = open_project(cx).await;
    for (ui_font_size, scale, density) in CONFIGURATIONS {
        configure(&mut project, ui_font_size, scale, density);
        let configuration = format!("at {ui_font_size} px, {scale}x, {density:?}");

        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the workspace with editor tabs {configuration}"),
        );

        project
            .workspace
            .update_in(&mut project.cx, |workspace, window, cx| {
                git_ui::branches_popup::open_modal(workspace, window, cx)
            });
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the branches popup {configuration}"),
        );
        let popup = bounds_of(&mut project, SurfaceKind::Popup.debug_selector());
        assert!(
            popup.size.width <= POPUP_MAX_CONTENT_WIDTH,
            "the branches popup stops at the standard width {configuration}: {popup:?}"
        );
        close_everything(&mut project);

        let context = repository_context(&mut project);
        project
            .workspace
            .update_in(&mut project.cx, |workspace, window, cx| {
                workspace.toggle_modal(window, cx, |window, cx| {
                    PushDialog::new(context, LONG_BRANCH.into(), window, cx)
                })
            });
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the push dialog {configuration}"),
        );
        let dialog = bounds_of(&mut project, SurfaceKind::Dialog.debug_selector());
        let rem_size = project.cx.update(|window, _| window.rem_size());
        assert_eq!(
            dialog.size.width,
            DialogWidth::Large.pixels(rem_size),
            "the push dialog has the Large standard width {configuration}"
        );
        assert!(
            project.cx.debug_bounds("CLOSE_BUTTON-dismiss").is_some(),
            "the push dialog closes with the standard close button {configuration}"
        );
        close_everything(&mut project);

        let context = repository_context(&mut project);
        project.cx.update(|_, cx| {
            context.notify(
                BranchNotice::info("")
                    .title(format!("Pushed 1 commit to origin/{LONG_BRANCH}"))
                    .action("Create Pull Request", |_, _| {}),
                cx,
            )
        });
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the push result balloon {configuration}"),
        );
        let balloon = bounds_of(&mut project, SurfaceKind::Balloon.debug_selector());
        assert_eq!(balloon.size.width, BALLOON_METRICS.width);
        let title = bounds_of(&mut project, "BALLOON_TITLE");
        let line_height = project.cx.update(|window, _| window.line_height());
        assert!(
            title.size.height > line_height * 1.5,
            "the push result title wraps instead of being cut off {configuration}: {title:?}"
        );
        close_everything(&mut project);

        let toast = project
            .workspace
            .update_in(&mut project.cx, |workspace, _, cx| {
                workspace.show_notification(NotificationId::unique::<Notices>(), cx, |cx| {
                    cx.new(|cx| {
                        MessageNotification::new("Settings could not be parsed", cx)
                            .with_title("Invalid settings")
                            .primary_message("Open Settings")
                    })
                });
                let toast = StatusToast::new("Fetched origin", cx, |toast, _| {
                    toast.action("View Log", |_, _| {})
                });
                workspace.toggle_status_toast(toast.clone(), cx);
                toast
            });
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("a message notification and a status toast {configuration}"),
        );
        let balloons = project
            .cx
            .debug_bounds_with_prefix(SurfaceKind::Balloon.debug_selector());
        assert_eq!(
            balloons.len(),
            2,
            "the toast is a balloon in the notification stack {configuration}"
        );
        for (_, balloon) in &balloons {
            assert_eq!(balloon.size.width, BALLOON_METRICS.width);
        }
        project
            .workspace
            .update_in(&mut project.cx, |workspace, _, cx| {
                workspace.toggle_status_toast(toast, cx)
            });
        close_everything(&mut project);

        project
            .cx
            .dispatch_action(zed_actions::command_palette::Toggle);
        project.cx.run_until_parked();
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the command palette {configuration}"),
        );
        close_everything(&mut project);

        let tab = project
            .cx
            .debug_bounds_with_prefix("TAB-")
            .into_iter()
            .map(|(_, bounds)| bounds)
            .next()
            .expect("an editor tab is painted");
        project
            .cx
            .simulate_mouse_down(tab.center(), MouseButton::Right, Modifiers::none());
        project
            .cx
            .simulate_mouse_up(tab.center(), MouseButton::Right, Modifiers::none());
        project.cx.run_until_parked();
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the tab context menu {configuration}"),
        );
        let viewport = project.cx.update(|window, _| window.viewport_size());
        project.cx.simulate_click(
            gpui::point(viewport.width / 2., viewport.height / 2.),
            Modifiers::none(),
        );
        project.cx.run_until_parked();
        assert!(
            project
                .cx
                .debug_bounds(SurfaceKind::Popup.debug_selector())
                .is_none(),
            "a click outside closes the tab context menu {configuration}"
        );

        let close = project
            .cx
            .debug_bounds_with_prefix("CLOSE_BUTTON-")
            .into_iter()
            .map(|(_, bounds)| bounds)
            .next()
            .expect("the active tab shows its close button");
        // An inactive tab reveals its close button only once the tab itself is hovered.
        project.cx.simulate_mouse_move(
            close.center() - gpui::point(px(20.), px(0.)),
            None,
            Modifiers::none(),
        );
        project.cx.run_until_parked();
        project
            .cx
            .simulate_mouse_move(close.center(), None, Modifiers::none());
        project
            .cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(2));
        project.cx.run_until_parked();
        assert_follows_the_ui_standard(
            &mut project.cx,
            &format!("the close tab tooltip {configuration}"),
        );
        assert!(
            project
                .cx
                .debug_bounds(SurfaceKind::Tooltip.debug_selector())
                .is_some(),
            "hovering the tab close button shows its tooltip {configuration}"
        );
        project
            .cx
            .simulate_mouse_move(gpui::point(px(1.), px(1.)), None, Modifiers::none());
        project.cx.run_until_parked();
    }
}

#[gpui::test]
async fn every_tool_window_but_the_project_panel_is_glass(cx: &mut TestAppContext) {
    let project = open_project(cx).await;
    project.workspace.read_with(&project.cx, |workspace, cx| {
        let project_panel = workspace
            .panel::<project_panel::ProjectPanel>(cx)
            .expect("the Project panel is part of the window");
        assert!(
            !project_panel.read(cx).glass_background(cx),
            "the Project panel keeps the background image visible instead of glass"
        );

        let glass_panels = [
            (
                "Terminal",
                workspace
                    .panel::<terminal_view::terminal_panel::TerminalPanel>(cx)
                    .map(|panel| panel.read(cx).glass_background(cx)),
            ),
            (
                "Git",
                workspace
                    .panel::<git_ui::git_panel::GitPanel>(cx)
                    .map(|panel| panel.read(cx).glass_background(cx)),
            ),
            (
                "Problems",
                workspace
                    .panel::<diagnostics::ProjectDiagnosticsPanel>(cx)
                    .map(|panel| panel.read(cx).glass_background(cx)),
            ),
            (
                "Search",
                workspace
                    .panel::<search_everywhere::SearchPanel>(cx)
                    .map(|panel| panel.read(cx).glass_background(cx)),
            ),
            (
                "Language Services",
                workspace
                    .panel::<language_tools::LanguageServicesPanel>(cx)
                    .map(|panel| panel.read(cx).glass_background(cx)),
            ),
        ];
        for (name, glass_background) in glass_panels {
            assert_eq!(
                glass_background,
                Some(true),
                "the {name} tool window is part of the window and is glass"
            );
        }
    });
}

/// The opaque fills painted inside the island of the tool window of panel type `T` that cover a
/// large part of it: on glass, those hide the blurred background the island is made of, which is
/// how a placeholder written for an opaque panel flashes over the glass. The window is measured in
/// the first frame after the tool window opens, when its content is still starting, and again
/// once everything has loaded.
fn opaque_fills_covering_the_island<T: workspace::Panel>(project: &mut Project) -> Vec<String> {
    use workspace::dock::DockPosition;

    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.focus_panel::<T>(window, cx);
        });
    let selector = project
        .workspace
        .read_with(&project.cx, |workspace, cx| {
            [
                (DockPosition::Left, "tool_window_left"),
                (DockPosition::Bottom, "tool_window_bottom"),
                (DockPosition::Right, "tool_window_right"),
            ]
            .into_iter()
            .find(|(position, _)| {
                workspace
                    .dock_at_position(*position)
                    .read(cx)
                    .panel::<T>()
                    .is_some()
            })
            .map(|(_, selector)| selector)
        })
        .expect("the panel lives in one of the docks");

    let mut offenders = Vec::new();
    for stage in ["while starting", "once loaded"] {
        if stage == "while starting" {
            project.cx.update(|window, cx| window.draw(cx).clear(cx));
        } else {
            project.cx.run_until_parked();
        }
        let island = bounds_of(project, selector);
        let (scale, quads, backdrops) = project.cx.update(|window, _| {
            (
                window.scale_factor(),
                window.painted_quads(),
                window.painted_backdrops(),
            )
        });
        let island = island.scale(scale);
        let island_area = island.size.width.0 * island.size.height.0;
        let glass_order = backdrops
            .iter()
            .filter(|backdrop| backdrop.bounds.contains(&island.center()))
            .map(|backdrop| backdrop.order)
            .max()
            .expect("the island blurs its background");
        offenders.extend(
            quads
                .into_iter()
                .filter(|quad| quad.order > glass_order)
                .filter(|quad| {
                    quad.background
                        .as_solid()
                        .is_some_and(|color| color.a >= 0.9)
                })
                .filter_map(|quad| {
                    let covered = quad.bounds.intersect(&island);
                    let area = covered.size.width.0.max(0.) * covered.size.height.0.max(0.);
                    (area >= island_area * 0.15).then(|| {
                        format!(
                            "{stage}: {:?} covers {:.0}% of the island",
                            quad.background.as_solid(),
                            area * 100. / island_area
                        )
                    })
                }),
        );
    }
    offenders
}

#[gpui::test]
async fn no_tool_window_covers_its_glass_with_an_opaque_fill(cx: &mut TestAppContext) {
    // Opening the Terminal tool window starts a real shell, whose reader runs on its own thread.
    cx.executor().allow_parking();
    let mut project = open_project(cx).await;
    // A background image is what makes an empty pane paint the editor background over it.
    project.cx.update(|window, cx| {
        let images = ui::WindowBackgroundImages {
            editor_and_tools: Some(ui::BackgroundImagePaintLayer {
                image: std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(4, 4),
                )])),
                mode: ui::BackgroundImageMode::Scale,
                alignment: ui::BackgroundImageAlignment::Center,
            }),
            empty_frame: None,
        };
        ui::BackgroundImageLayers::set_window(window.window_handle().window_id(), images, cx);
        window.refresh();
    });
    project.cx.run_until_parked();
    let mut offenders = Vec::new();
    for (name, fills) in [
        (
            "Terminal",
            opaque_fills_covering_the_island::<terminal_view::terminal_panel::TerminalPanel>(
                &mut project,
            ),
        ),
        (
            "Git",
            opaque_fills_covering_the_island::<git_ui::git_panel::GitPanel>(&mut project),
        ),
        (
            "Problems",
            opaque_fills_covering_the_island::<diagnostics::ProjectDiagnosticsPanel>(&mut project),
        ),
        (
            "Search",
            opaque_fills_covering_the_island::<search_everywhere::SearchPanel>(&mut project),
        ),
        (
            "Language Services",
            opaque_fills_covering_the_island::<language_tools::LanguageServicesPanel>(&mut project),
        ),
    ] {
        offenders.extend(fills.into_iter().map(|fill| format!("{name}: {fill}")));
    }
    assert!(
        offenders.is_empty(),
        "tool windows paint opaque fills over their glass:\n{}",
        offenders.join("\n")
    );
}

#[gpui::test]
async fn the_editor_and_the_project_panel_are_never_glass(cx: &mut TestAppContext) {
    let mut project = open_project(cx).await;
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.focus_panel::<project_panel::ProjectPanel>(window, cx);
            workspace.focus_panel::<git_ui::git_panel::GitPanel>(window, cx);
        });
    project.cx.run_until_parked();
    project.cx.update(|window, cx| window.draw(cx).clear(cx));

    let project_panel = bounds_of(&mut project, "tool_window_left");
    let editor = project
        .workspace
        .read_with(&project.cx, |workspace, cx| {
            workspace
                .active_item_as::<editor::Editor>(cx)
                .and_then(|editor| editor.read(cx).last_bounds().copied())
        })
        .expect("the open editor was painted");
    let (scale, backdrops) = project
        .cx
        .update(|window, _| (window.scale_factor(), window.painted_backdrops()));
    assert!(
        !backdrops.is_empty(),
        "the Git tool window next to them is glass, or this test checks nothing"
    );
    for backdrop in backdrops {
        assert!(
            !backdrop.bounds.intersects(&project_panel.scale(scale)),
            "glass over the Project panel: {:?}",
            backdrop.bounds
        );
        assert!(
            !backdrop.bounds.intersects(&editor.scale(scale)),
            "glass over the editor: {:?}",
            backdrop.bounds
        );
    }
}

#[gpui::test]
async fn the_tool_window_bars_repaint_the_frame_image_and_the_title_bar_is_solid(
    cx: &mut TestAppContext,
) {
    let mut project = open_project(cx).await;
    project.cx.update(|window, cx| {
        let images = ui::WindowBackgroundImages {
            editor_and_tools: Some(ui::BackgroundImagePaintLayer {
                image: test_background_image(),
                mode: ui::BackgroundImageMode::Scale,
                alignment: ui::BackgroundImageAlignment::Center,
            }),
            empty_frame: None,
        };
        ui::BackgroundImageLayers::set_window(window.window_handle().window_id(), images, cx);
        window.refresh();
    });
    project.cx.run_until_parked();
    project.cx.update(|window, cx| window.draw(cx).clear(cx));

    let title_bar = bounds_of(
        &mut project,
        title_bar::platform_title_bar::PLATFORM_TITLE_BAR_DEBUG_SELECTOR,
    );
    let tool_window_bar = bounds_of(&mut project, "tool_window_bar_left");
    let (scale, viewport, backdrops, quads, images) = project.cx.update(|window, _| {
        (
            window.scale_factor(),
            window.viewport_size(),
            window.painted_backdrops(),
            window.painted_quads(),
            window.painted_polychrome_sprites(),
        )
    });

    let tool_window_bar = tool_window_bar.scale(scale);
    let name = "left tool window bar";
    assert!(
        !backdrops
            .iter()
            .any(|backdrop| backdrop.bounds.contains(&tool_window_bar.center())),
        "the {name} is opaque, not glass"
    );
    let bar_fill_order = quads
        .iter()
        .filter(|quad| {
            quad.bounds == tool_window_bar
                && quad
                    .background
                    .as_solid()
                    .is_some_and(|color| color.a >= 0.9)
        })
        .map(|quad| quad.order)
        .max()
        .unwrap_or_else(|| panic!("the {name} paints an opaque theme fill"));
    let bar_image = images
        .iter()
        .find(|image| image.order > bar_fill_order && image.content_mask.bounds == tool_window_bar)
        .unwrap_or_else(|| panic!("the {name} repaints the frame image over its opaque fill"));
    assert_background_image_placement(&images, bar_image, viewport, scale);

    let title_bar = title_bar.scale(scale);
    let fill_order = quads
        .iter()
        .filter(|quad| quad.bounds == title_bar)
        .filter_map(|quad| {
            quad.background
                .as_solid()
                .filter(|color| color.a == 1.)
                .map(|_| quad.order)
        })
        .max()
        .expect("the title bar fills itself with an opaque theme colour");
    assert!(
        !backdrops
            .iter()
            .any(|backdrop| backdrop.bounds.contains(&title_bar.center())),
        "the title bar is solid, not glass"
    );
    assert!(
        images.iter().any(|image| {
            image.order > fill_order
                && image.bounds.intersects(&title_bar)
                && image.content_mask.bounds.intersects(&title_bar)
        }),
        "the title bar repaints the frame image over its opaque fill"
    );
}

#[gpui::test]
async fn the_empty_breadcrumb_strip_is_solid_and_does_not_show_the_wallpaper(
    cx: &mut TestAppContext,
) {
    let mut project = open_project(cx).await;
    project.cx.update(|window, cx| {
        let images = ui::WindowBackgroundImages {
            editor_and_tools: Some(ui::BackgroundImagePaintLayer {
                image: std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(4, 4),
                )])),
                mode: ui::BackgroundImageMode::Scale,
                alignment: ui::BackgroundImageAlignment::Center,
            }),
            empty_frame: None,
        };
        ui::BackgroundImageLayers::set_window(window.window_handle().window_id(), images, cx);
        window.refresh();
    });
    project.cx.run_until_parked();
    project.cx.update(|window, cx| window.draw(cx).clear(cx));

    let strip = bounds_of(&mut project, "breadcrumb_strip");
    let (scale, quads, images) = project.cx.update(|window, _| {
        (
            window.scale_factor(),
            window.painted_quads(),
            window.painted_polychrome_sprites(),
        )
    });
    let strip = strip.scale(scale);
    let editor_background = project
        .cx
        .update(|_, cx| ui::ActiveTheme::theme(cx).colors().editor_background);
    let fill_order = quads
        .iter()
        .filter(|quad| quad.bounds == strip)
        .filter(|quad| quad.background.as_solid() == Some(editor_background))
        .map(|quad| quad.order)
        .max()
        .expect("the strip fills itself with the editor background");
    let images_over_the_fill = images
        .iter()
        .filter(|image| image.order > fill_order && image.content_mask.bounds.intersects(&strip))
        .count();
    assert_eq!(
        images_over_the_fill, 0,
        "an empty strip that shows the wallpaper like the editor reads as a gap between the editor and the tool window"
    );
}

/// The opacity of the glass of the surface tagged `selector`: 0 when it draws nothing yet.
fn glass_opacity_of(project: &mut Project, selector: &'static str) -> f32 {
    project.cx.update(|window, cx| window.draw(cx).clear(cx));
    let Some(surface) = project.cx.debug_bounds(selector) else {
        return 0.;
    };
    let (scale, backdrops) = project
        .cx
        .update(|window, _| (window.scale_factor(), window.painted_backdrops()));
    let surface = surface.scale(scale);
    backdrops
        .iter()
        .filter(|backdrop| {
            (backdrop.bounds.origin.x.0 - surface.origin.x.0).abs() < 1.
                && (backdrop.bounds.origin.y.0 - surface.origin.y.0).abs() < 1.
                && (backdrop.bounds.size.width.0 - surface.size.width.0).abs() < 1.
        })
        .map(|backdrop| backdrop.opacity)
        .fold(0., f32::max)
}

#[gpui::test]
async fn surfaces_come_in_and_leave_with_their_motion(cx: &mut TestAppContext) {
    let mut project = open_project(cx).await;
    project
        .cx
        .update(|_, cx| ui::enable_surface_motion(true, cx));
    let popup = SurfaceKind::Popup.debug_selector();

    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            git_ui::branches_popup::open_modal(workspace, window, cx)
        });
    project.cx.run_until_parked();
    let first_frame = glass_opacity_of(&mut project, popup);
    assert!(
        first_frame < 0.5,
        "the branches popup starts to appear, it does not pop in: {first_frame}"
    );
    project
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(60));
    let on_its_way = glass_opacity_of(&mut project, popup);
    assert!(
        on_its_way > first_frame && on_its_way < 1.,
        "the popup fades in over its enter time: {first_frame} then {on_its_way}"
    );
    project
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    assert_eq!(glass_opacity_of(&mut project, popup), 1., "then it settles");

    project.cx.dispatch_action(menu::Cancel);
    project.cx.run_until_parked();
    project
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(40));
    let leaving = glass_opacity_of(&mut project, popup);
    assert!(
        leaving > 0. && leaving < 1.,
        "a dismissed popup fades out instead of vanishing: {leaving}"
    );
    project
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    project.cx.run_until_parked();
    assert_eq!(
        glass_opacity_of(&mut project, popup),
        0.,
        "after its exit time nothing of it is left"
    );

    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.close_all_docks(window, cx);
        });
    project.cx.run_until_parked();
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.focus_panel::<git_ui::git_panel::GitPanel>(window, cx);
        });
    project.cx.run_until_parked();
    let island = "tool_window_bottom";
    let opening = glass_opacity_of(&mut project, island);
    assert!(
        opening < 0.5,
        "an opened tool window slides in rather than appearing at once: {opening}"
    );
    project
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    assert_eq!(glass_opacity_of(&mut project, island), 1.);

    project.cx.update(|_, cx| cx.set_reduce_motion(true));
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            git_ui::branches_popup::open_modal(workspace, window, cx)
        });
    project.cx.run_until_parked();
    assert_eq!(
        glass_opacity_of(&mut project, popup),
        1.,
        "with Reduce Motion the popup appears settled"
    );
}

fn focus_project_panel(project: &mut Project) {
    project
        .workspace
        .update_in(&mut project.cx, |workspace, window, cx| {
            workspace.focus_panel::<project_panel::ProjectPanel>(window, cx);
        });
    project.cx.run_until_parked();
}

fn redraw(project: &mut Project) {
    project.cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn painted_quad_at(project: &mut Project, position: gpui::Point<gpui::Pixels>) -> gpui::Quad {
    let (scale, quads) = project
        .cx
        .update(|window, _| (window.scale_factor(), window.painted_quads()));
    let position = position.scale(scale);
    quads
        .into_iter()
        .filter(|quad| {
            quad.bounds.contains(&position)
                && quad.content_mask.bounds.contains(&position)
                && quad.background.as_solid().is_some_and(|color| color.a > 0.)
        })
        .max_by_key(|quad| quad.order)
        .expect("a solid quad is painted at the position")
}

fn within(actual: gpui::Pixels, expected: gpui::Pixels) -> bool {
    f32::from(actual - expected).abs() <= 0.5
}

#[gpui::test]
async fn project_panel_and_editor_have_a_deliberate_gutter_divider(cx: &mut TestAppContext) {
    let mut project = open_project(cx).await;
    configure(&mut project, 15., 2., UiDensity::Default);
    focus_project_panel(&mut project);
    redraw(&mut project);

    let left_island = bounds_of(&mut project, "tool_window_left");
    let center_island = bounds_of(&mut project, "center_island");
    let divider = bounds_of(&mut project, "dock_divider_left");
    let handle = bounds_of(&mut project, "dock_resize_handle_left");
    let content = bounds_of(&mut project, "tool_window_content_left");
    let list = bounds_of(&mut project, "project_panel_list");

    assert_eq!(divider.size.width, px(2.));
    assert!(divider.top() - left_island.top() >= px(8.));
    assert!(left_island.bottom() - divider.bottom() >= px(8.));
    assert!(divider.size.height >= left_island.size.height - px(32.));
    let gutter_center = (left_island.right() + center_island.left()) / 2.;
    assert!(within(divider.center().x, gutter_center));
    assert!(left_island.right() < divider.left());
    assert!(divider.right() < center_island.left());
    assert!(list.right() < divider.left());
    assert!(content.right() < divider.left());

    assert_eq!(handle.size.width, px(6.));
    assert!(handle.contains(&divider.center()));
    assert!(handle.size.width > divider.size.width);

    let divider_color = project
        .cx
        .update(|_, cx| ui::ActiveTheme::theme(cx).colors().border_variant);
    assert!(divider_color.a >= 0.9);
    assert_ne!(divider_color, workspace::stripe_separator_color(false));
    assert_ne!(divider_color, workspace::stripe_separator_color(true));
    let scale = project.cx.update(|window, _| window.scale_factor());
    let divider_quad = painted_quad_at(&mut project, divider.center());
    assert_eq!(divider_quad.background.as_solid(), Some(divider_color));
    assert!(divider_quad.bounds.size.width.0 >= 2. * scale - 0.5);
    assert!(
        divider_quad.corner_radii.top_left.0 > 0.5,
        "the gutter divider is a rounded capsule"
    );

    let hover_color = project
        .cx
        .update(|_, cx| ui::ActiveTheme::theme(cx).colors().border_focused);
    assert_ne!(hover_color, divider_color);
    project
        .cx
        .simulate_mouse_move(divider.center(), None, Modifiers::none());
    redraw(&mut project);
    let hovered_quad = painted_quad_at(&mut project, divider.center());
    assert_eq!(
        hovered_quad.background.as_solid(),
        Some(hover_color),
        "hovering the gutter highlights its divider"
    );
    project
        .cx
        .simulate_mouse_move(gpui::point(px(1.), px(1.)), None, Modifiers::none());
    redraw(&mut project);

    project.cx.update(|_, cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.islands.get_or_insert_default().enabled = Some(false);
            });
        });
    });
    project.cx.run_until_parked();
    redraw(&mut project);

    let panel = bounds_of(&mut project, "tool_window_left");
    let divider = bounds_of(&mut project, "dock_divider_left");
    let handle = bounds_of(&mut project, "dock_resize_handle_left");
    let content = bounds_of(&mut project, "tool_window_content_left");
    assert_eq!(divider.size.width, px(2.));
    assert!(within(divider.right(), panel.right()));
    assert!(within(divider.left(), panel.right() - px(2.)));
    assert!(divider.top() - panel.top() >= px(8.));
    assert!(panel.bottom() - divider.bottom() >= px(8.));
    assert!(content.right() <= divider.left());
    assert_eq!(handle.size.width, px(6.));
    assert!(handle.contains(&divider.center()));
    let classic_divider_color = project
        .cx
        .update(|_, cx| ui::ActiveTheme::theme(cx).colors().border);
    let classic_quad = painted_quad_at(&mut project, divider.center());
    assert_eq!(
        classic_quad.background.as_solid(),
        Some(classic_divider_color)
    );
    assert!(
        classic_quad.corner_radii.top_left.0 > 0.5,
        "the classic divider is rounded too"
    );
    let editor = project
        .workspace
        .read_with(&project.cx, |workspace, cx| {
            workspace
                .active_item_as::<editor::Editor>(cx)
                .and_then(|editor| editor.read(cx).last_bounds().copied())
        })
        .expect("the open editor was painted");
    assert!(divider.right() <= editor.left() + px(0.5));
}

#[gpui::test]
async fn double_clicking_the_dock_divider_resets_the_panel_size(cx: &mut TestAppContext) {
    let mut project = open_project(cx).await;
    configure(&mut project, 15., 2., UiDensity::Default);
    focus_project_panel(&mut project);
    redraw(&mut project);

    let initial_width = bounds_of(&mut project, "tool_window_left").size.width;
    let dock = project
        .workspace
        .read_with(&project.cx, |workspace, _| workspace.left_dock().clone());
    let panel = dock
        .read_with(&project.cx, |dock, _| dock.active_panel().cloned())
        .expect("the Project panel is active in the left dock");
    dock.update_in(&mut project.cx, |dock, _window, cx| {
        dock.set_panel_size_state(
            panel.as_ref(),
            workspace::dock::PanelSizeState {
                size: Some(px(420.)),
                flex: None,
            },
            cx,
        );
    });
    project.cx.run_until_parked();
    redraw(&mut project);
    let resized_state = dock
        .read_with(&project.cx, |dock, _| {
            dock.stored_panel_size_state(panel.as_ref())
        })
        .expect("the dock stores the panel size state");
    assert_eq!(resized_state.size, Some(px(420.)));
    let default_size = project
        .cx
        .update(|window, cx| panel.default_size(window, cx));

    let handle = bounds_of(&mut project, "dock_resize_handle_left");
    assert_eq!(handle.size.width, px(6.));
    project.cx.simulate_event(gpui::MouseDownEvent {
        position: handle.center(),
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    project.cx.simulate_event(gpui::MouseUpEvent {
        position: handle.center(),
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    project.cx.run_until_parked();

    let reset_state = dock
        .read_with(&project.cx, |dock, _| {
            dock.stored_panel_size_state(panel.as_ref())
        })
        .expect("the dock keeps the panel size state");
    assert_eq!(
        reset_state.size,
        Some(default_size),
        "double-clicking the divider resets the panel to its default size"
    );
    assert_ne!(reset_state.size, Some(px(420.)));
    redraw(&mut project);
    assert!(within(
        bounds_of(&mut project, "tool_window_left").size.width,
        initial_width
    ));
}

#[gpui::test]
async fn project_panel_tree_is_inset_below_a_header_hairline(cx: &mut TestAppContext) {
    let mut project = open_project(cx).await;
    let project_panel = project
        .workspace
        .read_with(&project.cx, |workspace, cx| {
            workspace.panel::<project_panel::ProjectPanel>(cx)
        })
        .expect("the Project panel is part of the workspace");
    assert!(
        !project_panel.read_with(&project.cx, |panel, cx| panel.glass_background(cx)),
        "the Project panel stays opaque"
    );

    for (density, inset_x, inset_top, inset_bottom, row_inset) in [
        (UiDensity::Comfortable, px(6.), px(6.), px(4.), px(12.)),
        (UiDensity::Default, px(6.), px(6.), px(4.), px(12.)),
        (UiDensity::Compact, px(4.), px(4.), px(2.), px(8.)),
    ] {
        configure(&mut project, 15., 2., density);
        focus_project_panel(&mut project);
        redraw(&mut project);

        let root = bounds_of(&mut project, "project_panel_root");
        let content = bounds_of(&mut project, "project_panel_content");
        let list = bounds_of(&mut project, "project_panel_list");
        let blank = bounds_of(&mut project, "project_panel_blank_area");
        let hairline = bounds_of(&mut project, "project_panel_header_hairline");
        let divider = bounds_of(&mut project, "dock_divider_left");

        assert_eq!(hairline.top(), root.top());
        assert_eq!(hairline.left(), root.left());
        assert_eq!(hairline.size.width, root.size.width);
        assert_eq!(hairline.size.height, px(1.));
        let hairline_color = project
            .cx
            .update(|_, cx| ui::ActiveTheme::theme(cx).colors().border_variant);
        let hairline_quad = painted_quad_at(&mut project, hairline.center());
        assert_eq!(
            hairline_quad.background.as_solid(),
            Some(hairline_color),
            "the panel header has a hairline above the tree at {density:?}"
        );

        assert_eq!(content.top(), root.top());
        assert_eq!(content.left(), root.left());
        assert_eq!(content.right(), root.right());
        assert_eq!(list.left() - content.left(), inset_x);
        assert_eq!(content.right() - list.right(), inset_x);
        assert_eq!(list.top() - content.top(), inset_top);
        assert!(within(content.bottom() - blank.bottom(), inset_bottom));
        assert!(list.right() < divider.left());
        assert!(content.right() < divider.left());

        let labels = project
            .cx
            .debug_bounds_with_prefix("project_panel_entry_label_");
        assert!(
            !labels.is_empty(),
            "the Project tree renders row labels at {density:?}"
        );
        for (_, label) in labels {
            assert!(
                label.right() <= list.right() - row_inset + px(0.5),
                "a row label keeps its right padding at {density:?}: label {label:?}, list {list:?}"
            );
        }
        let rows = project.cx.debug_bounds_with_prefix("project_panel_row_");
        assert!(
            !rows.is_empty(),
            "the Project tree renders rows at {density:?}"
        );
        for (_, row) in rows {
            assert!(row.left() + px(0.5) >= list.left());
            assert!(row.right() <= list.right() + px(0.5));
        }
    }
}

#[test]
fn within_accepts_exact_matches() {
    assert!(within(px(12.), px(12.)));
}

#[test]
fn within_accepts_positive_tolerance_boundary() {
    assert!(within(px(10.5), px(10.)));
}

#[test]
fn within_accepts_negative_tolerance_boundary() {
    assert!(within(px(9.5), px(10.)));
}

#[test]
fn within_rejects_values_beyond_positive_tolerance() {
    assert!(!within(px(10.51), px(10.)));
}

#[test]
fn within_rejects_values_beyond_negative_tolerance() {
    assert!(!within(px(9.49), px(10.)));
}

#[test]
fn within_is_symmetric_around_the_expected_value() {
    assert_eq!(within(px(20.5), px(20.)), within(px(19.5), px(20.)));
    assert!(within(px(20.25), px(20.75)));
}

#[test]
fn ui_standard_lists_every_surface_kind_once() {
    let selectors = ui::SurfaceKind::ALL
        .into_iter()
        .map(|kind| kind.debug_selector())
        .collect::<Vec<_>>();
    assert_eq!(
        selectors,
        vec![
            "SURFACE-Popup",
            "SURFACE-Dialog",
            "SURFACE-Balloon",
            "SURFACE-Tooltip",
        ]
    );
    let mut unique = selectors.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), selectors.len());
}

#[test]
fn popup_standard_is_twelve_pixel_glass_with_eight_pixel_margin() {
    let standard = ui::SurfaceKind::Popup.standard();
    assert_eq!(standard.corner_radius, px(12.));
    assert_eq!(standard.border_width, px(1.));
    assert_eq!(standard.viewport_margin, px(8.));
    assert_eq!(standard.material, ui::SurfaceMaterial::Glass);
}

#[test]
fn dialog_standard_is_sixteen_pixel_glass_with_wide_margin() {
    let standard = ui::SurfaceKind::Dialog.standard();
    assert_eq!(standard.corner_radius, px(16.));
    assert_eq!(standard.border_width, px(1.));
    assert_eq!(standard.content_inset, px(12.));
    assert_eq!(standard.viewport_margin, px(32.));
    assert_eq!(standard.material, ui::SurfaceMaterial::Glass);
}

#[test]
fn balloon_standard_follows_balloon_metrics() {
    let standard = ui::SurfaceKind::Balloon.standard();
    assert_eq!(standard.corner_radius, BALLOON_METRICS.corner_radius);
    assert_eq!(standard.border_width, BALLOON_METRICS.border_stroke_width);
    assert_eq!(standard.content_inset, BALLOON_METRICS.window_inset);
    assert_eq!(standard.viewport_margin, BALLOON_METRICS.window_inset);
    assert_eq!(standard.material, ui::SurfaceMaterial::Glass);
}

#[test]
fn tooltip_standard_is_opaque_with_popup_margin() {
    let standard = ui::SurfaceKind::Tooltip.standard();
    assert_eq!(standard.material, ui::SurfaceMaterial::Opaque);
    assert_eq!(standard.border_width, px(1.));
    assert_eq!(standard.viewport_margin, px(8.));
    assert!(standard.corner_radius > px(0.));
}

#[test]
fn popup_fits_to_viewport_keeping_its_margin() {
    let fitted = ui::SurfaceKind::Popup.fit_to_viewport(
        gpui::size(px(2000.), px(1000.)),
        gpui::size(px(800.), px(600.)),
    );
    assert_eq!(fitted.width, px(784.));
    assert_eq!(fitted.height, px(584.));
}

#[test]
fn fitted_surface_does_not_grow_beyond_preferred_size() {
    let fitted = ui::SurfaceKind::Popup.fit_to_viewport(
        gpui::size(px(200.), px(100.)),
        gpui::size(px(800.), px(600.)),
    );
    assert_eq!(fitted.width, px(200.));
    assert_eq!(fitted.height, px(100.));
}

#[test]
fn fitted_surface_clamps_to_zero_for_a_tiny_viewport() {
    let fitted = ui::SurfaceKind::Dialog
        .fit_to_viewport(gpui::size(px(200.), px(100.)), gpui::size(px(10.), px(10.)));
    assert_eq!(fitted.width, px(0.));
    assert_eq!(fitted.height, px(0.));
}

#[test]
fn fitted_surface_rounds_to_whole_pixels() {
    let fitted = ui::SurfaceKind::Popup.fit_to_viewport(
        gpui::size(px(100.4), px(50.6)),
        gpui::size(px(800.), px(600.)),
    );
    assert_eq!(fitted.width, px(100.));
    assert_eq!(fitted.height, px(51.));
}

#[test]
fn dialog_fit_uses_the_wider_dialog_margin() {
    let fitted = ui::SurfaceKind::Dialog.fit_to_viewport(
        gpui::size(px(200.), px(200.)),
        gpui::size(px(100.), px(100.)),
    );
    assert_eq!(fitted.width, px(36.));
    assert_eq!(fitted.height, px(36.));
}

#[test]
fn popup_max_content_width_is_balanced_for_eliding_rows() {
    assert_eq!(POPUP_MAX_CONTENT_WIDTH, px(560.));
}

#[test]
fn header_close_button_is_a_twenty_pixel_circle() {
    let metrics = ui::CloseButtonSize::Header.metrics();
    assert_eq!(metrics.box_side, px(20.));
    assert_eq!(metrics.icon_side, px(16.));
    assert_eq!(metrics.hover_radius, px(10.));
}

#[test]
fn inline_close_button_is_a_sixteen_pixel_circle() {
    let metrics = ui::CloseButtonSize::Inline.metrics();
    assert_eq!(metrics.box_side, px(16.));
    assert_eq!(metrics.icon_side, px(16.));
    assert_eq!(metrics.hover_radius, px(8.));
}

#[test]
fn close_button_hover_alpha_matches_the_new_ui() {
    assert_eq!(ui::CLOSE_BUTTON_HOVER_ALPHA, 0.13);
}

#[test]
fn dialog_width_small_medium_large_pixels() {
    assert_eq!(ui::DialogWidth::Small.pixels(px(16.)), px(480.));
    assert_eq!(ui::DialogWidth::Medium.pixels(px(16.)), px(576.));
    assert_eq!(ui::DialogWidth::Large.pixels(px(16.)), px(768.));
}

#[test]
fn dialog_width_rounds_pixels_for_fractional_rem_sizes() {
    assert_eq!(ui::DialogWidth::Small.pixels(px(13.3)), px(399.));
    assert_eq!(ui::DialogWidth::Medium.pixels(px(13.3)), px(479.));
}

#[test]
fn concentric_radius_subtracts_the_inset() {
    assert_eq!(ui::concentric_radius(px(16.), px(12.)), px(4.));
    assert_eq!(ui::concentric_radius(px(12.), px(12.)), px(0.));
}

#[test]
fn concentric_radius_never_goes_negative() {
    assert_eq!(ui::concentric_radius(px(8.), px(12.)), px(0.));
    assert_eq!(ui::concentric_radius(px(0.), px(4.)), px(0.));
}

#[test]
fn concentric_radius_with_zero_inset_is_the_outer_radius() {
    assert_eq!(ui::concentric_radius(px(16.), px(0.)), px(16.));
}

#[test]
fn dialog_metrics_keep_button_groups_and_title_spacing() {
    let metrics = ui::DIALOG_METRICS;
    assert_eq!(metrics.padding_x, px(11.));
    assert_eq!(metrics.header_padding_top, px(11.));
    assert_eq!(metrics.header_padding_bottom, px(8.));
    assert_eq!(metrics.section_gap, px(8.));
}

#[test]
fn dialog_metrics_keep_footer_and_button_gaps() {
    let metrics = ui::DIALOG_METRICS;
    assert_eq!(metrics.footer_padding_top, px(12.));
    assert_eq!(metrics.footer_padding_bottom, px(11.));
    assert_eq!(metrics.button_gap, px(12.));
    assert_eq!(metrics.button_group_gap, px(20.));
    assert_eq!(metrics.title_icon_gap, px(8.));
}

#[test]
fn tooltip_cursor_offset_clears_the_pointer() {
    assert_eq!(ui::TOOLTIP_CURSOR_OFFSET, px(17.));
}

#[test]
fn ui_test_configurations_cover_default_and_compact_density() {
    assert!(
        CONFIGURATIONS
            .iter()
            .any(|(_, _, density)| *density == UiDensity::Default)
    );
    assert!(
        CONFIGURATIONS
            .iter()
            .any(|(_, _, density)| *density == UiDensity::Compact)
    );
}

#[test]
fn ui_test_configurations_use_positive_font_sizes_and_scales() {
    for (font_size, scale, _) in CONFIGURATIONS {
        assert!(font_size > 0.);
        assert!(scale > 0.);
    }
}

#[test]
fn ui_test_configurations_include_non_retina_and_retina_displays() {
    assert!(CONFIGURATIONS.iter().any(|(_, scale, _)| *scale == 1.));
    assert!(CONFIGURATIONS.iter().any(|(_, scale, _)| *scale == 2.));
}

#[gpui::test]
async fn the_tool_window_bar_has_a_rounded_divider_and_keeps_the_background_image(
    cx: &mut TestAppContext,
) {
    let mut project = open_project(cx).await;
    project.cx.update(|window, cx| {
        let images = ui::WindowBackgroundImages {
            editor_and_tools: Some(ui::BackgroundImagePaintLayer {
                image: test_background_image(),
                mode: ui::BackgroundImageMode::Scale,
                alignment: ui::BackgroundImageAlignment::Center,
            }),
            empty_frame: None,
        };
        ui::BackgroundImageLayers::set_window(window.window_handle().window_id(), images, cx);
        window.refresh();
    });
    project.cx.run_until_parked();
    let mut bar_widths = Vec::new();

    for density in [UiDensity::Default, UiDensity::Compact] {
        configure(
            &mut project,
            if density == UiDensity::Compact {
                20.
            } else {
                15.
            },
            2.,
            density,
        );
        focus_project_panel(&mut project);
        redraw(&mut project);

        let scale = project.cx.update(|window, _| window.scale_factor());
        let bar = bounds_of(&mut project, "tool_window_bar_left");
        let button = bounds_of(&mut project, "tool_window_button_left_0");
        let divider = bounds_of(&mut project, "tool_window_bar_divider_left");
        bar_widths.push(bar.size.width);
        assert_eq!(button.left(), bar.left());
        assert!(within(button.right(), bar.right() - px(1.)));
        assert!(within(bar.size.width, button.size.width + px(1.)));
        assert_eq!(divider.size.width, px(2.));
        assert_eq!(divider.top() - bar.top(), px(12.));
        assert_eq!(bar.bottom() - divider.bottom(), px(12.));
        assert_eq!(divider.right(), bar.right());

        let bar_physical = bar.scale(scale);
        let divider_physical = divider.scale(scale);
        let (viewport, quads, backdrops, images) = project.cx.update(|window, _| {
            (
                window.viewport_size(),
                window.painted_quads(),
                window.painted_backdrops(),
                window.painted_polychrome_sprites(),
            )
        });
        let border_variant = project
            .cx
            .update(|_, cx| ui::ActiveTheme::theme(cx).colors().border_variant);
        assert!(border_variant.a >= 0.9);
        let divider_quad = quads
            .iter()
            .find(|quad| {
                quad.bounds == divider_physical
                    && quad.background.as_solid() == Some(border_variant)
            })
            .expect("the left tool window bar divider matches the project/editor divider colour");
        assert!(
            divider_quad.corner_radii.top_left.0 > 0.5
                && divider_quad.corner_radii.bottom_right.0 > 0.5,
            "the left tool window bar divider is a rounded capsule"
        );
        let bar_fill = quads
            .iter()
            .filter(|quad| {
                quad.bounds == bar_physical
                    && quad
                        .background
                        .as_solid()
                        .is_some_and(|color| color.a >= 0.9)
            })
            .max_by_key(|quad| quad.order)
            .unwrap_or_else(|| panic!("the bar paints an opaque fill at {density:?}"));
        assert!(
            bar_fill.border_widths.left.0 == 0.
                && bar_fill.border_widths.right.0 == 0.
                && bar_fill.border_widths.top.0 == 0.
                && bar_fill.border_widths.bottom.0 == 0.,
            "the tool window bar has no full-height hairline border at {density:?}"
        );
        assert!(
            !backdrops
                .iter()
                .any(|backdrop| backdrop.bounds.contains(&bar_physical.center())),
            "the tool window bar is opaque, not glass at {density:?}"
        );
        let bar_image = images
            .iter()
            .find(|image| image.content_mask.bounds == bar_physical)
            .expect("the tool window bar repaints the background image");
        assert!(
            bar_image.order > bar_fill.order,
            "the tool window bar image paints over its opaque fill"
        );
        assert_eq!(
            bar_image.content_mask.corner_radii.top_left, bar_fill.corner_radii.top_left,
            "the tool window bar image is clipped to the bar's rounded bounds"
        );
        assert!(
            bar_image.content_mask.corner_radii.top_left.0 > 0.5,
            "the tool window bar image has the island corner radius"
        );
        assert_background_image_placement(&images, bar_image, viewport, scale);

        if let Some(right_bar) = project.cx.debug_bounds("tool_window_bar_right") {
            let right_divider = bounds_of(&mut project, "tool_window_bar_divider_right");
            assert_eq!(right_divider.size.width, px(2.));
            assert_eq!(right_divider.top() - right_bar.top(), px(12.));
            assert_eq!(right_bar.bottom() - right_divider.bottom(), px(12.));
            assert_eq!(right_divider.left(), right_bar.left());
            let right_bar = right_bar.scale(scale);
            let right_divider = right_divider.scale(scale);
            let right_divider_quad = quads
                .iter()
                .find(|quad| {
                    quad.bounds == right_divider
                        && quad.background.as_solid() == Some(border_variant)
                })
                .expect(
                    "the right tool window bar divider matches the project/editor divider colour",
                );
            assert!(
                right_divider_quad.corner_radii.top_left.0 > 0.5
                    && right_divider_quad.corner_radii.bottom_right.0 > 0.5,
                "the right tool window bar divider is a rounded capsule"
            );
            assert!(
                quads.iter().any(|quad| {
                    quad.bounds == right_bar
                        && quad
                            .background
                            .as_solid()
                            .is_some_and(|color| color.a >= 0.9)
                }),
                "the right tool window bar paints its opaque fill"
            );
            let right_image = images
                .iter()
                .find(|image| image.content_mask.bounds == right_bar)
                .unwrap_or_else(|| {
                    panic!("the right tool window bar repaints the background image")
                });
            assert_background_image_placement(&images, right_image, viewport, scale);
        }
    }
    assert!(
        bar_widths[0] > bar_widths[1],
        "compact density keeps the narrower tool window stripe"
    );
}
