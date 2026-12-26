use cosmic_text::fontdb::{Database, Source};
use itertools::Itertools as _;
use std::{borrow::Cow, sync::Arc};

/// Adds the fonts that the app ships. They win over installed ones of the same name, as on macOS.
/// Otherwise the text would look different on every machine.
pub(crate) fn add_app_fonts(database: &mut Database, fonts: Vec<Cow<'static, [u8]>>) {
    let added = fonts
        .into_iter()
        .flat_map(|bytes| database.load_font_source(Source::Binary(Arc::new(bytes))))
        .collect_vec();
    let families = added
        .iter()
        .filter_map(|id| database.face(*id))
        .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .collect_vec();
    let replaced = database
        .faces()
        .filter(|face| !matches!(face.source, Source::Binary(_)))
        .filter(|face| {
            let mut names = face.families.iter().map(|(name, _)| name);
            names.any(|name| families.contains(name))
        })
        .map(|face| face.id)
        .collect_vec();
    for id in replaced {
        database.remove_face(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_fonts_of_the_app_replace_installed_ones_of_the_same_name() {
        let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
        let mut database = Database::new();
        for installed in ["lilex/Lilex-Regular.ttf", "inter/Inter-Regular.ttf"] {
            database
                .load_font_file(fonts.join(installed))
                .expect("the font is in the repository");
        }

        let lilex = include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf");
        add_app_fonts(&mut database, vec![Cow::Borrowed(lilex)]);

        let mut faces = database
            .faces()
            .flat_map(|face| {
                let from_app = matches!(face.source, Source::Binary(_));
                face.families.iter().map(move |(name, _)| (name, from_app))
            })
            .collect_vec();
        faces.sort();
        assert_eq!(
            faces,
            [(&"Inter".to_string(), false), (&"Lilex".to_string(), true)]
        );
    }
}
