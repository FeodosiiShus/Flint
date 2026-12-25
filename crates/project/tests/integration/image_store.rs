use fs::FakeFs;
use gpui::TestAppContext;
use project::Project;
use project::ProjectPath;
use project::image_store::*;
use serde_json::json;
use settings::SettingsStore;
use util::rel_path::rel_path;

pub fn init_test(cx: &mut TestAppContext) {
    zlog::init_test();

    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
    });
}

#[gpui::test]
async fn test_image_not_loaded_twice(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());

    fs.insert_tree("/root", json!({})).await;
    // Create a png file that consists of a single white pixel
    fs.insert_file(
        "/root/image_1.png",
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ],
    )
    .await;

    let project = Project::test(fs, ["/root".as_ref()], cx).await;

    let worktree_id = cx.update(|cx| project.read(cx).worktrees(cx).next().unwrap().read(cx).id());

    let project_path = ProjectPath {
        worktree_id,
        path: rel_path("image_1.png").into(),
    };

    let (task1, task2) = project.update(cx, |project, cx| {
        (
            project.open_image(project_path.clone(), cx),
            project.open_image(project_path.clone(), cx),
        )
    });

    let image1 = task1.await.unwrap();
    let image2 = task2.await.unwrap();

    assert_eq!(image1, image2);
}

#[gpui::test]
fn test_compute_metadata_from_bytes() {
    // Single white pixel PNG
    let png_bytes = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let metadata = ImageItem::compute_metadata_from_bytes(&png_bytes).unwrap();

    assert_eq!(metadata.width, 1);
    assert_eq!(metadata.height, 1);
    assert_eq!(metadata.file_size, png_bytes.len() as u64);
    assert_eq!(metadata.format, image::ImageFormat::Png);
    assert!(metadata.colors.is_some());
}

#[gpui::test]
fn image_metadata_is_read_without_decoding_the_pixels() {
    let picture = image::DynamicImage::from(image::RgbImage::from_fn(640, 480, |x, y| {
        image::Rgb([x as u8, y as u8, (x * y) as u8])
    }));
    let encode = |format| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    };

    for format in [
        image::ImageFormat::Png,
        image::ImageFormat::Jpeg,
        image::ImageFormat::Gif,
        image::ImageFormat::WebP,
        image::ImageFormat::Bmp,
        image::ImageFormat::Tiff,
        image::ImageFormat::Tga,
    ] {
        let bytes = encode(format);
        let decoded = image::load_from_memory_with_format(&bytes, format).unwrap();
        let metadata = ImageItem::compute_metadata_from_bytes(&bytes).unwrap();
        assert_eq!((metadata.width, metadata.height), (640, 480), "{format:?}");
        assert_eq!(
            metadata.colors.unwrap().bits_per_pixel() as u16,
            decoded.color().bits_per_pixel(),
            "{format:?}"
        );
    }

    let mut cut_off = encode(image::ImageFormat::Png);
    cut_off.truncate(cut_off.len() / 2);
    assert!(image::load_from_memory(&cut_off).is_err());
    let metadata = ImageItem::compute_metadata_from_bytes(&cut_off).unwrap();
    assert_eq!((metadata.width, metadata.height), (640, 480));
}

#[gpui::test]
fn an_image_too_large_to_decode_is_refused() {
    // The header of a bitmap of 30,000 by 30,000 pixels without its 2.7 GB of pixels.
    let mut header = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    header.extend(30_000_i32.to_le_bytes());
    header.extend(30_000_i32.to_le_bytes());
    header.extend([1, 0, 24, 0]);
    header.extend([0; 24]);
    let error = ImageItem::compute_metadata_from_bytes(&header).unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<image::ImageError>(),
            Some(image::ImageError::Limits(_))
        ),
        "{error}"
    );
}

#[gpui::test]
async fn test_opens_formats_without_gpui_support(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({})).await;

    let gray = image::DynamicImage::from(image::Rgba32FImage::from_pixel(
        3,
        2,
        image::Rgba([0.5, 0.5, 0.5, 1.0]),
    ));
    let formats = [
        ("image.tga", image::ImageFormat::Tga, 128),
        ("image.qoi", image::ImageFormat::Qoi, 128),
        ("image.ff", image::ImageFormat::Farbfeld, 128),
        ("image.hdr", image::ImageFormat::Hdr, 188),
        ("image.exr", image::ImageFormat::OpenExr, 188),
    ];
    for (name, format, _) in formats {
        let image = match format {
            image::ImageFormat::Farbfeld => gray.to_rgba16().into(),
            image::ImageFormat::Hdr => gray.to_rgb32f().into(),
            image::ImageFormat::OpenExr => gray.clone(),
            _ => image::DynamicImage::from(gray.to_rgba8()),
        };
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, format).unwrap();
        fs.insert_file(format!("/root/{name}"), bytes.into_inner())
            .await;
    }

    let project = Project::test(fs, ["/root".as_ref()], cx).await;
    let worktree_id = cx.update(|cx| project.read(cx).worktrees(cx).next().unwrap().read(cx).id());

    for (name, format, expected_gray) in formats {
        let path = ProjectPath {
            worktree_id,
            path: rel_path(name).into(),
        };
        let item = project
            .update(cx, |project, cx| project.open_image(path, cx))
            .await
            .unwrap_or_else(|error| panic!("failed to open {name}: {error:#}"));
        item.read_with(cx, |item, _| {
            assert_eq!(
                item.image_metadata.map(|metadata| metadata.format),
                Some(format)
            );
            let decoded = image::load_from_memory(item.image.bytes())
                .unwrap()
                .to_rgba8();
            assert_eq!(decoded.dimensions(), (3, 2), "{name}");
            let [red, _, _, alpha] = decoded.get_pixel(0, 0).0;
            assert!(red.abs_diff(expected_gray) <= 1, "{name}: {red}");
            assert_eq!(alpha, 255, "{name}");
        });
    }
}
