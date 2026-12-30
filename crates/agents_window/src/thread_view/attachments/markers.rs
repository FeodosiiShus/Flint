use std::any::TypeId;

use editor::display_map::FoldPlaceholder;

use super::ImageMarkerPlaceholder;

pub(crate) fn is_image_placeholder(placeholder: &FoldPlaceholder) -> bool {
    placeholder.type_tag == Some(TypeId::of::<ImageMarkerPlaceholder>())
}
