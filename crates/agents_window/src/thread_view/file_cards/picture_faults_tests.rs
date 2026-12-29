use std::sync::Arc;

use gpui::{DevicePixels, SvgRenderer, size};

use super::preview::picture_thumbnail;

const LARGE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="1000"><rect width="1000" height="1000" fill="#ff8800"/></svg>"##;

#[test]
fn a_large_svg_is_rasterised_at_its_shown_size() {
    let renderer = SvgRenderer::new(Arc::new(()));
    let (frame, shown) =
        picture_thumbnail(LARGE_SVG.as_bytes(), &renderer).expect("the SVG has a thumbnail");
    assert_eq!(shown, size(360., 360.));
    assert_eq!(frame.size(0), size(DevicePixels(720), DevicePixels(720)));
}
