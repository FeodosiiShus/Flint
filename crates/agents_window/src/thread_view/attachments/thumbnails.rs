//! The attached and sent pictures, as small ones that open large.

use super::*;

pub(in crate::thread_view) fn sent_images(row: usize, images: &[NamedImage]) -> Div {
    h_flex()
        .flex_wrap()
        .justify_end()
        .gap(px(8.))
        .children(images.iter().enumerate().map(|(index, image)| {
            let number = index + 1;
            div().flex_none().child(viewable(
                format!("sent-image-{row}-{number}"),
                viewed(images.iter()),
                index,
                Thumbnail::new(image.image.clone()),
            ))
        }))
}

pub(super) fn viewed<'a>(images: impl Iterator<Item = &'a NamedImage>) -> Arc<[ViewedPicture]> {
    images
        .map(|image| ViewedPicture::Data {
            image: image.image.clone(),
            name: image.name.clone(),
        })
        .collect()
}

pub(super) fn thumbnail(
    pasted: &PastedImage,
    pictures: Arc<[ViewedPicture]>,
    index: usize,
    editor: Entity<Editor>,
    backdrop: Hsla,
) -> Div {
    let number = pasted.number;
    div()
        .relative()
        .flex_none()
        .child(viewable(
            format!("attached-image-{number}"),
            pictures,
            index,
            Thumbnail::new(pasted.image.clone()),
        ))
        .child(
            named(
                format!("remove-attached-image-{number}"),
                CloseButton::new(("remove-attached-image", number), CloseButtonSize::Inline)
                    .icon_color(Color::Default)
                    .aria_label(format!("Remove Image #{number}"))
                    .tooltip(Tooltip::text("Remove Image"))
                    .on_click(move |_, window, cx| {
                        remove_marker(&editor, number, cx);
                        window.focus(&editor.focus_handle(cx), cx);
                    }),
            )
            .absolute()
            .top(REMOVE_INSET)
            .right(REMOVE_INSET)
            .size(REMOVE_BACKDROP_SIZE)
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(backdrop),
        )
}
