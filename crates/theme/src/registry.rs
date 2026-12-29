use std::sync::Arc;
use std::{fmt::Debug, path::Path};

use anyhow::Result;
use collections::HashMap;
use gpui::{App, AssetSource, Global, SharedString};
use parking_lot::RwLock;
use thiserror::Error;

use crate::{
    Appearance, AppearanceContent, ChevronIcons, DEFAULT_ICON_THEME_NAME, DirectoryIcons,
    IconDefinition, IconTheme, IconThemeFamilyContent, Theme, ThemeFamily, default_icon_theme,
};

/// The metadata for a theme.
#[derive(Debug, Clone)]
pub struct ThemeMeta {
    /// The name of the theme.
    pub name: SharedString,
    /// The appearance of the theme.
    pub appearance: Appearance,
}

/// An error indicating that the theme with the given name was not found.
#[derive(Debug, Error, Clone)]
#[error("theme not found: {0}")]
pub struct ThemeNotFoundError(pub SharedString);

/// An error indicating that the icon theme with the given name was not found.
#[derive(Debug, Error, Clone)]
#[error("icon theme not found: {0}")]
pub struct IconThemeNotFoundError(pub SharedString);

/// The global [`ThemeRegistry`].
///
/// This newtype exists for obtaining a unique [`TypeId`](std::any::TypeId) when
/// inserting the [`ThemeRegistry`] into the context as a global.
///
/// This should not be exposed outside of this module.
#[derive(Default)]
struct GlobalThemeRegistry(Arc<ThemeRegistry>);

impl std::ops::DerefMut for GlobalThemeRegistry {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl std::ops::Deref for GlobalThemeRegistry {
    type Target = Arc<ThemeRegistry>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Global for GlobalThemeRegistry {}

struct ThemeRegistryState {
    themes: HashMap<SharedString, Arc<Theme>>,
    icon_themes: HashMap<SharedString, Arc<IconTheme>>,
    /// Whether the extensions have been loaded yet.
    extensions_loaded: bool,
}

/// The registry for themes.
pub struct ThemeRegistry {
    state: RwLock<ThemeRegistryState>,
    assets: Box<dyn AssetSource>,
}

impl ThemeRegistry {
    /// Returns the global [`ThemeRegistry`].
    pub fn global(cx: &App) -> Arc<Self> {
        cx.global::<GlobalThemeRegistry>().0.clone()
    }

    /// Returns the global [`ThemeRegistry`].
    ///
    /// Inserts a default [`ThemeRegistry`] if one does not yet exist.
    pub fn default_global(cx: &mut App) -> Arc<Self> {
        cx.default_global::<GlobalThemeRegistry>().0.clone()
    }

    /// Returns the global [`ThemeRegistry`] if it exists.
    pub fn try_global(cx: &mut App) -> Option<Arc<Self>> {
        cx.try_global::<GlobalThemeRegistry>().map(|t| t.0.clone())
    }

    /// Sets the global [`ThemeRegistry`].
    pub(crate) fn set_global(assets: Box<dyn AssetSource>, cx: &mut App) {
        cx.set_global(GlobalThemeRegistry(Arc::new(ThemeRegistry::new(assets))));
    }

    /// Returns the asset source used by this registry.
    pub fn assets(&self) -> &dyn AssetSource {
        self.assets.as_ref()
    }

    /// Creates a new [`ThemeRegistry`] with the given [`AssetSource`].
    pub fn new(assets: Box<dyn AssetSource>) -> Self {
        let registry = Self {
            state: RwLock::new(ThemeRegistryState {
                themes: HashMap::default(),
                icon_themes: HashMap::default(),
                extensions_loaded: false,
            }),
            assets,
        };

        // We're loading the Zed default theme, as we need a theme to be loaded
        // for tests.
        registry.insert_theme_families([crate::fallback_themes::zed_default_themes()]);

        let default_icon_theme = crate::default_icon_theme();
        registry
            .state
            .write()
            .icon_themes
            .insert(default_icon_theme.name.clone(), default_icon_theme);

        registry
    }

    /// Returns whether the extensions have been loaded.
    pub fn extensions_loaded(&self) -> bool {
        self.state.read().extensions_loaded
    }

    /// Sets the flag indicating that the extensions have loaded.
    pub fn set_extensions_loaded(&self) {
        self.state.write().extensions_loaded = true;
    }

    /// Inserts the given theme families into the registry.
    pub fn insert_theme_families(&self, families: impl IntoIterator<Item = ThemeFamily>) {
        for family in families.into_iter() {
            self.insert_themes(family.themes);
        }
    }

    /// Registers theme families for use in tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn register_test_themes(&self, families: impl IntoIterator<Item = ThemeFamily>) {
        self.insert_theme_families(families);
    }

    /// Registers icon themes for use in tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn register_test_icon_themes(&self, icon_themes: impl IntoIterator<Item = IconTheme>) {
        let mut state = self.state.write();
        for icon_theme in icon_themes {
            state
                .icon_themes
                .insert(icon_theme.name.clone(), Arc::new(icon_theme));
        }
    }

    /// Inserts the given themes into the registry.
    pub fn insert_themes(&self, themes: impl IntoIterator<Item = Theme>) {
        let mut state = self.state.write();
        for theme in themes.into_iter() {
            state.themes.insert(theme.name.clone(), Arc::new(theme));
        }
    }

    /// Removes the themes with the given names from the registry.
    pub fn remove_user_themes(&self, themes_to_remove: &[SharedString]) {
        self.state
            .write()
            .themes
            .retain(|name, _| !themes_to_remove.contains(name))
    }

    /// Removes all themes from the registry.
    pub fn clear(&self) {
        self.state.write().themes.clear();
    }

    /// Returns the names of all themes in the registry.
    pub fn list_names(&self) -> Vec<SharedString> {
        let mut names = self.state.read().themes.keys().cloned().collect::<Vec<_>>();
        names.sort();
        names
    }

    /// Returns the metadata of all themes in the registry.
    pub fn list(&self) -> Vec<ThemeMeta> {
        self.state
            .read()
            .themes
            .values()
            .map(|theme| ThemeMeta {
                name: theme.name.clone(),
                appearance: theme.appearance(),
            })
            .collect()
    }

    /// Returns the theme with the given name.
    pub fn get(&self, name: &str) -> Result<Arc<Theme>, ThemeNotFoundError> {
        self.state
            .read()
            .themes
            .get(name)
            .ok_or_else(|| ThemeNotFoundError(name.to_string().into()))
            .cloned()
    }

    /// Returns the default icon theme.
    pub fn default_icon_theme(&self) -> Result<Arc<IconTheme>, IconThemeNotFoundError> {
        self.get_icon_theme(DEFAULT_ICON_THEME_NAME)
    }

    /// Returns the metadata of all icon themes in the registry.
    pub fn list_icon_themes(&self) -> Vec<ThemeMeta> {
        self.state
            .read()
            .icon_themes
            .values()
            .map(|theme| ThemeMeta {
                name: theme.name.clone(),
                appearance: theme.appearance,
            })
            .collect()
    }

    /// Returns the icon theme with the specified name.
    pub fn get_icon_theme(&self, name: &str) -> Result<Arc<IconTheme>, IconThemeNotFoundError> {
        self.state
            .read()
            .icon_themes
            .get(name)
            .ok_or_else(|| IconThemeNotFoundError(name.to_string().into()))
            .cloned()
    }

    /// Removes the icon themes with the given names from the registry.
    pub fn remove_icon_themes(&self, icon_themes_to_remove: &[SharedString]) {
        self.state
            .write()
            .icon_themes
            .retain(|name, _| !icon_themes_to_remove.contains(name))
    }

    /// Loads the icon theme from the icon theme family and adds it to the registry.
    ///
    /// The `icons_root_dir` parameter indicates the root directory from which
    /// the relative paths to icons in the theme should be resolved against.
    pub fn load_icon_theme(
        &self,
        icon_theme_family: IconThemeFamilyContent,
        icons_root_dir: &Path,
    ) -> Result<()> {
        let resolve_icon_path = |path: SharedString| {
            icons_root_dir
                .join(path.as_ref())
                .to_string_lossy()
                .to_string()
                .into()
        };

        let default_icon_theme = default_icon_theme();

        let mut state = self.state.write();
        for icon_theme in icon_theme_family.themes {
            let mut file_stems = default_icon_theme.file_stems.clone();
            file_stems.extend(icon_theme.file_stems);

            let mut file_suffixes = default_icon_theme.file_suffixes.clone();
            file_suffixes.extend(icon_theme.file_suffixes);

            let mut named_directory_icons = default_icon_theme.named_directory_icons.clone();
            named_directory_icons.extend(icon_theme.named_directory_icons.into_iter().map(
                |(key, value)| {
                    (
                        key,
                        DirectoryIcons {
                            collapsed: value.collapsed.map(resolve_icon_path),
                            expanded: value.expanded.map(resolve_icon_path),
                        },
                    )
                },
            ));

            let icon_theme = IconTheme {
                id: uuid::Uuid::new_v4().to_string(),
                name: icon_theme.name.into(),
                appearance: match icon_theme.appearance {
                    AppearanceContent::Light => Appearance::Light,
                    AppearanceContent::Dark => Appearance::Dark,
                },
                directory_icons: DirectoryIcons {
                    collapsed: icon_theme.directory_icons.collapsed.map(resolve_icon_path),
                    expanded: icon_theme.directory_icons.expanded.map(resolve_icon_path),
                },
                named_directory_icons,
                chevron_icons: ChevronIcons {
                    collapsed: icon_theme.chevron_icons.collapsed.map(resolve_icon_path),
                    expanded: icon_theme.chevron_icons.expanded.map(resolve_icon_path),
                },
                file_stems,
                file_suffixes,
                file_icons: icon_theme
                    .file_icons
                    .into_iter()
                    .map(|(key, icon)| {
                        (
                            key,
                            IconDefinition {
                                path: resolve_icon_path(icon.path),
                            },
                        )
                    })
                    .collect(),
            };

            state
                .icon_themes
                .insert(icon_theme.name.clone(), Arc::new(icon_theme));
        }

        Ok(())
    }
}

impl Default for ThemeRegistry {
    fn default() -> Self {
        Self::new(Box::new(()))
    }
}

#[cfg(test)]
mod tests {
    use crate::{DirectoryIconsContent, IconDefinitionContent, IconThemeContent, fallback_themes};

    use super::*;

    fn theme(name: &str, appearance: Appearance) -> Theme {
        let mut theme = fallback_themes::zed_default_dark();
        theme.name = name.to_string().into();
        theme.appearance = appearance;
        theme
    }

    fn icon_family(themes: Vec<IconThemeContent>) -> IconThemeFamilyContent {
        IconThemeFamilyContent {
            name: "Family".into(),
            author: "Author".into(),
            themes,
        }
    }

    fn icon_theme(name: &str, appearance: AppearanceContent) -> IconThemeContent {
        IconThemeContent {
            name: name.into(),
            appearance,
            directory_icons: DirectoryIconsContent::default(),
            named_directory_icons: Default::default(),
            chevron_icons: Default::default(),
            file_stems: Default::default(),
            file_suffixes: Default::default(),
            file_icons: Default::default(),
        }
    }

    #[test]
    fn themes_are_listed_replaced_and_removed_by_name() {
        let registry = ThemeRegistry::default();
        registry.clear();
        registry.insert_themes([
            theme("Zulu", Appearance::Light),
            theme("Alpha", Appearance::Dark),
        ]);
        registry.insert_themes([theme("Zulu", Appearance::Dark)]);

        assert_eq!(registry.list_names(), ["Alpha", "Zulu"]);
        let mut listed = registry
            .list()
            .into_iter()
            .map(|meta| (meta.name, meta.appearance))
            .collect::<Vec<_>>();
        listed.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(
            listed,
            [
                ("Alpha".into(), Appearance::Dark),
                ("Zulu".into(), Appearance::Dark)
            ]
        );

        registry.remove_user_themes(&["Alpha".into()]);
        assert_eq!(registry.list_names(), ["Zulu"]);
        assert_eq!(
            registry.get("Alpha").err().map(|error| error.to_string()),
            Some("theme not found: Alpha".to_string())
        );
    }

    #[test]
    fn clearing_themes_keeps_the_icon_themes() {
        let registry = ThemeRegistry::default();
        assert!(registry.get(crate::DEFAULT_DARK_THEME).is_ok());

        registry.clear();

        assert!(registry.list_names().is_empty());
        assert!(registry.default_icon_theme().is_ok());
    }

    #[test]
    fn extensions_count_as_loaded_once_they_say_so() {
        let registry = ThemeRegistry::default();
        assert!(!registry.extensions_loaded());
        registry.set_extensions_loaded();
        assert!(registry.extensions_loaded());
    }

    #[test]
    fn a_loaded_icon_theme_resolves_its_paths_and_keeps_the_default_icons() {
        let registry = ThemeRegistry::default();
        let mut content = icon_theme("Custom", AppearanceContent::Light);
        content.directory_icons.collapsed = Some("folder.svg".into());
        content.chevron_icons.expanded = Some("down.svg".into());
        content.named_directory_icons.insert(
            "src".into(),
            DirectoryIconsContent {
                collapsed: None,
                expanded: Some("src.svg".into()),
            },
        );
        content.file_stems.insert("Makefile".into(), "make".into());
        content.file_suffixes.insert("rs".into(), "ferris".into());
        content.file_icons.insert(
            "make".into(),
            IconDefinitionContent {
                path: "make.svg".into(),
            },
        );

        registry
            .load_icon_theme(icon_family(vec![content]), Path::new("/icons"))
            .expect("icon theme loads");

        let loaded = registry.get_icon_theme("Custom").expect("loaded theme");
        let resolved = |name: &str| Some(SharedString::from(format!("/icons/{name}")));
        assert_eq!(loaded.appearance, Appearance::Light);
        assert_eq!(loaded.directory_icons.collapsed, resolved("folder.svg"));
        assert_eq!(loaded.chevron_icons.expanded, resolved("down.svg"));
        assert_eq!(
            loaded.named_directory_icons["src"].expanded,
            resolved("src.svg")
        );
        assert_eq!(
            loaded.file_icons.get("make").map(|icon| icon.path.clone()),
            resolved("make.svg")
        );
        assert_eq!(loaded.file_stems["Makefile"], "make");
        assert_eq!(loaded.file_suffixes["rs"], "ferris");

        let default = default_icon_theme();
        assert_eq!(loaded.file_suffixes["md"], default.file_suffixes["md"]);
        assert_eq!(
            loaded.file_stems["Dockerfile"],
            default.file_stems["Dockerfile"]
        );
        assert!(loaded.named_directory_icons.contains_key(".github"));
    }

    #[test]
    fn icon_themes_are_replaced_and_removed_by_name() {
        let registry = ThemeRegistry::default();
        for appearance in [AppearanceContent::Light, AppearanceContent::Dark] {
            let content = vec![
                icon_theme("Replaced", appearance),
                icon_theme("Dropped", appearance),
            ];
            registry
                .load_icon_theme(icon_family(content), Path::new("/icons"))
                .expect("icon themes load");
        }

        registry.remove_icon_themes(&["Dropped".into()]);

        let mut listed = registry
            .list_icon_themes()
            .into_iter()
            .map(|meta| (meta.name.to_string(), meta.appearance))
            .collect::<Vec<_>>();
        listed.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(
            listed,
            [
                ("Replaced".to_string(), Appearance::Dark),
                (
                    crate::DEFAULT_ICON_THEME_NAME.to_string(),
                    default_icon_theme().appearance
                )
            ]
        );
        assert_eq!(
            registry
                .get_icon_theme("Dropped")
                .err()
                .map(|error| error.to_string()),
            Some("icon theme not found: Dropped".to_string())
        );
    }
}
