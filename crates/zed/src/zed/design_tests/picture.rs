use super::*;
use serde_json::json;

pub(super) fn limited_picture([red, green, blue]: [u8; 3], is_light: bool) -> [f32; 3] {
    let channels = [f32::from(red), f32::from(green), f32::from(blue)];
    let luminance = (channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722) / 255.;
    let factor = if is_light {
        ((1. - 0.66) / (1. - luminance)).min(1.)
    } else {
        (0.36 / luminance).min(1.)
    };
    std::array::from_fn(|index| {
        let channel = channels[index];
        let limited = if is_light {
            255. - (255. - channel) * factor
        } else {
            channel * factor
        };
        limited.round().clamp(0., 255.)
    })
}

pub(super) async fn set_picture(
    project: &mut Project,
    fs: &FakeFs,
    picture: Option<(&str, [u8; 3])>,
) {
    let path = match picture {
        Some((name, [red, green, blue])) => {
            let mut encoded = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(64, 64, image::Rgba([red, green, blue, 255]))
                .write_to(&mut encoded, image::ImageFormat::Png)
                .expect("the picture encodes");
            let path = Path::new(PICTURE_DIRECTORY).join(name);
            fs.insert_tree(PICTURE_DIRECTORY, json!({})).await;
            fs.insert_file(&path, encoded.into_inner()).await;
            Some(path)
        }
        None => None,
    };
    let expected = path.is_some().then_some(PICTURE_OPACITY);
    project.cx.update(|_, cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.background_image =
                    path.map(|path| settings::BackgroundImageSettingsContent {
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
    let published = project.cx.update(|window, cx| {
        ui::BackgroundImageLayers::layer(
            window.window_handle().window_id(),
            ui::BackgroundImageTarget::EditorAndTools,
            cx,
        )
        .map(|layer| layer.opacity)
    });
    assert_eq!(published, expected, "the window publishes the picture");
}

pub(super) fn pictures_at(
    project: &mut Project,
    position: Point<Pixels>,
) -> Vec<gpui::PolychromeSprite> {
    let (scale, sprites) = project
        .cx
        .update(|window, _| (window.scale_factor(), window.painted_polychrome_sprites()));
    let position = position.scale(scale);
    sprites
        .into_iter()
        .filter(|sprite| {
            sprite.bounds.contains(&position) && sprite.content_mask.bounds.contains(&position)
        })
        .collect()
}

pub(super) fn blur_groups(project: &mut Project) -> usize {
    redraw(project);
    let backdrops = project.cx.update(|window, _| window.painted_backdrops());
    backdrops
        .iter()
        .filter(|backdrop| backdrop.opacity > 0.)
        .map(|backdrop| (backdrop.order, backdrop.blur_radius.0.to_bits()))
        .collect::<BTreeSet<_>>()
        .len()
}

/// The sidebar meets the editor island, so the frame shows between the two islands.
pub(super) fn gap_between_the_islands(project: &mut Project) -> Point<Pixels> {
    let editor = bounds_of(project, "center_island");
    let bottom = bounds_of(project, "tool_window_bottom");
    point(editor.center().x, (editor.bottom() + bottom.top()) / 2.)
}
