#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
mod extension_snippet;
pub mod format;
mod registry;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::Result;
use collections::{BTreeMap, BTreeSet, HashMap};
use format::VsSnippetsFile;
use fs::Fs;
use futures::stream::StreamExt;
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, Task, WeakEntity};
pub use registry::*;
use util::ResultExt;

pub fn init(cx: &mut App) {
    SnippetRegistry::init_global(cx);
    extension_snippet::init(cx);
}

/// Language name, or `None` if the snippet file is global.
type SnippetKind = Option<String>;
fn file_stem_to_key(stem: &str) -> SnippetKind {
    if stem == "snippets" {
        None
    } else {
        Some(stem.to_owned())
    }
}

pub fn file_to_snippets(
    file_contents: VsSnippetsFile,
    source: &Path,
) -> impl Iterator<Item = Result<Arc<Snippet>>> {
    file_contents
        .snippets
        .into_iter()
        .map(move |(name, snippet)| {
            let snippet_name = name.clone();
            let prefixes = snippet
                .prefix
                .map_or_else(move || vec![snippet_name], |prefixes| prefixes.into());
            let description = snippet
                .description
                .map(|description| description.to_string());
            let body = snippet.body.to_string();
            match snippet::Snippet::parse(&body) {
                Ok(_) => Ok(Arc::new(Snippet {
                    body,
                    prefix: prefixes,
                    description,
                    name,
                })),
                Err(e) => Err(anyhow::anyhow!(
                    "Invalid snippet '{name}' in {source:?}: {e:#}"
                )),
            }
        })
}

// Snippet with all of the metadata
#[derive(Debug)]
pub struct Snippet {
    pub prefix: Vec<String>,
    pub body: String,
    pub description: Option<String>,
    pub name: String,
}

async fn process_updates(
    this: WeakEntity<SnippetProvider>,
    entries: Vec<PathBuf>,
    mut cx: AsyncApp,
) -> Result<()> {
    let fs = this.read_with(&cx, |this, _| this.fs.clone())?;
    for entry_path in entries {
        if entry_path
            .extension()
            .is_none_or(|extension| extension != "json")
        {
            continue;
        }
        let entry_metadata = fs.metadata(&entry_path).await.ok().flatten();
        // Entry could have been removed, in which case we should no longer show completions for it.
        let entry_exists = entry_metadata.is_some();
        if entry_metadata.is_some_and(|entry| entry.is_dir) {
            // Don't process dirs.
            continue;
        }
        let Some(stem) = entry_path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let key = file_stem_to_key(stem);

        let contents = if entry_exists {
            fs.load(&entry_path).await.ok()
        } else {
            None
        };

        this.update(&mut cx, move |this, _| {
            let snippets_of_kind = this.snippets.entry(key).or_default();
            if entry_exists {
                let Some(file_contents) = contents else {
                    return;
                };
                let Ok(as_json) = serde_json_lenient::from_str::<VsSnippetsFile>(&file_contents)
                else {
                    return;
                };
                let snippets = file_to_snippets(as_json, entry_path.as_path());
                *snippets_of_kind.entry(entry_path).or_default() =
                    snippets.filter_map(Result::log_err).collect();
            } else {
                snippets_of_kind.remove(&entry_path);
            }
        })?;
    }
    Ok(())
}

async fn initial_scan(
    this: WeakEntity<SnippetProvider>,
    path: Arc<Path>,
    cx: AsyncApp,
) -> Result<()> {
    let fs = this.read_with(&cx, |this, _| this.fs.clone())?;
    let entries = fs.read_dir(&path).await;
    if let Ok(entries) = entries {
        let entries = entries
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        process_updates(this, entries, cx).await?;
    }
    Ok(())
}

pub struct SnippetProvider {
    fs: Arc<dyn Fs>,
    snippets: HashMap<SnippetKind, BTreeMap<PathBuf, Vec<Arc<Snippet>>>>,
    watch_tasks: Vec<Task<Result<()>>>,
}

// Watches global snippet directory, is created just once and reused across multiple projects
struct GlobalSnippetWatcher(Entity<SnippetProvider>);

impl GlobalSnippetWatcher {
    fn new(fs: Arc<dyn Fs>, cx: &mut App) -> Self {
        let global_snippets_dir = paths::snippets_dir();
        let provider = cx.new(|_cx| SnippetProvider {
            fs,
            snippets: Default::default(),
            watch_tasks: vec![],
        });
        provider.update(cx, |this, cx| this.watch_directory(global_snippets_dir, cx));
        Self(provider)
    }
}

impl gpui::Global for GlobalSnippetWatcher {}

impl SnippetProvider {
    pub fn new(fs: Arc<dyn Fs>, dirs_to_watch: BTreeSet<PathBuf>, cx: &mut App) -> Entity<Self> {
        cx.new(move |cx| {
            if !cx.has_global::<GlobalSnippetWatcher>() {
                let global_watcher = GlobalSnippetWatcher::new(fs.clone(), cx);
                cx.set_global(global_watcher);
            }
            let mut this = Self {
                fs,
                watch_tasks: Vec::new(),
                snippets: Default::default(),
            };

            for dir in dirs_to_watch {
                this.watch_directory(&dir, cx);
            }

            this
        })
    }

    /// Add directory to be watched for content changes
    fn watch_directory(&mut self, path: &Path, cx: &Context<Self>) {
        let path: Arc<Path> = Arc::from(path);

        self.watch_tasks.push(cx.spawn(async move |this, cx| {
            let fs = this.read_with(cx, |this, _| this.fs.clone())?;
            let watched_path = path.clone();
            let watcher = fs.watch(&watched_path, Duration::from_secs(1));
            initial_scan(this.clone(), path, cx.clone()).await?;

            let (mut entries, _) = watcher.await;
            while let Some(entries) = entries.next().await {
                process_updates(
                    this.clone(),
                    entries.into_iter().map(|event| event.path).collect(),
                    cx.clone(),
                )
                .await?;
            }
            Ok(())
        }));
    }

    fn lookup_snippets<'a, const LOOKUP_GLOBALS: bool>(
        &'a self,
        language: &'a SnippetKind,
        cx: &App,
    ) -> Vec<Arc<Snippet>> {
        let mut user_snippets: Vec<_> = self
            .snippets
            .get(language)
            .cloned()
            .unwrap_or_default()
            .into_values()
            .flat_map(|snippets| snippets.into_iter())
            .collect();
        if LOOKUP_GLOBALS {
            if let Some(global_watcher) = cx.try_global::<GlobalSnippetWatcher>() {
                user_snippets.extend(
                    global_watcher
                        .0
                        .read(cx)
                        .lookup_snippets::<false>(language, cx),
                );
            }

            let Some(registry) = SnippetRegistry::try_global(cx) else {
                return user_snippets;
            };

            let registry_snippets = registry.get_snippets(language);
            user_snippets.extend(registry_snippets);
        }

        user_snippets
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn add_snippet_for_test(
        &mut self,
        language: SnippetKind,
        path: PathBuf,
        snippet: Vec<Arc<Snippet>>,
    ) {
        self.snippets
            .entry(language)
            .or_default()
            .insert(path, snippet);
    }

    pub fn snippets_for(&self, language: SnippetKind, cx: &App) -> Vec<Arc<Snippet>> {
        let mut requested_snippets = self.lookup_snippets::<true>(&language, cx);

        if language.is_some() {
            // Look up global snippets as well.
            requested_snippets.extend(self.lookup_snippets::<true>(&None, cx));
        }
        requested_snippets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs::FakeFs;
    use gpui;
    use gpui::TestAppContext;
    use indoc::indoc;

    #[gpui::test]
    fn test_lookup_snippets_dup_registry_snippets(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.background_executor.clone());
        cx.update(|cx| {
            SnippetRegistry::init_global(cx);
            SnippetRegistry::global(cx)
                .register_snippets(
                    "ruby".as_ref(),
                    indoc! {r#"
                    {
                      "Log to console": {
                        "prefix": "log",
                        "body": ["console.info(\"Hello, ${1:World}!\")", "$0"],
                        "description": "Logs to console"
                      }
                    }
            "#},
                )
                .unwrap();
            let provider = SnippetProvider::new(fs.clone(), Default::default(), cx);
            cx.update_entity(&provider, |provider, cx| {
                assert_eq!(1, provider.snippets_for(Some("ruby".to_owned()), cx).len());
            });
        });
    }

    fn read_snippets(json: &str) -> Vec<Result<Arc<Snippet>>> {
        let file = serde_json_lenient::from_str(json).expect("the fixture is a snippet file");
        file_to_snippets(file, Path::new("/project/rust.json")).collect()
    }

    #[test]
    fn a_snippet_takes_its_fields_from_the_file() {
        let cases: [(&str, &str, &[&str], Option<&str>); 4] = [
            (
                r#"{"Name": {"prefix": "hello", "body": "Hello ${1:World}", "description": "Greets"}}"#,
                "Hello ${1:World}",
                &["hello"],
                Some("Greets"),
            ),
            (
                r#"{"Name": {"prefix": ["log", "lg"], "body": ["a {", "  $0", "}"], "description": ["First", "Second"]}}"#,
                "a {\n  $0\n}",
                &["log", "lg"],
                Some("First\nSecond"),
            ),
            (
                r#"{"Name": {"body": "\\$schema: ${1:a ${2:b}}"}}"#,
                "\\$schema: ${1:a ${2:b}}",
                &["Name"],
                None,
            ),
            (r#"{"Name": {"prefix": [], "body": ""}}"#, "", &[], None),
        ];
        for (json, body, prefix, description) in cases {
            let snippets = read_snippets(json);
            let [Ok(snippet)] = snippets.as_slice() else {
                panic!("expected one snippet from {json}, got {snippets:?}");
            };
            assert_eq!(snippet.name, "Name", "{json}");
            assert_eq!(snippet.body, body, "{json}");
            assert_eq!(snippet.prefix, prefix, "{json}");
            assert_eq!(snippet.description.as_deref(), description, "{json}");
        }
    }

    #[test]
    fn a_broken_body_is_reported_with_its_snippet_and_file() {
        let snippets =
            read_snippets(r#"{"Good": {"body": "ok $1"}, "Broken Snippet": {"body": "${1"}}"#);
        assert_eq!(snippets.iter().filter(|result| result.is_ok()).count(), 1);
        let errors: Vec<_> = snippets
            .into_iter()
            .filter_map(Result::err)
            .map(|error| error.to_string())
            .collect();
        let [error] = errors.as_slice() else {
            panic!("expected one error, got {errors:?}");
        };
        assert!(
            error.contains("Invalid snippet 'Broken Snippet' in \"/project/rust.json\""),
            "{error}"
        );
    }

    #[test]
    fn registering_skips_broken_snippets_and_rejects_broken_files() {
        let registry = SnippetRegistry::new();
        for contents in ["{ not json", r#"{"NoBody": {"prefix": "n"}}"#] {
            assert!(
                registry
                    .register_snippets(Path::new("rust.json"), contents)
                    .is_err(),
                "{contents}"
            );
        }
        registry
            .register_snippets(
                Path::new("rust.json"),
                r#"{"Good": {"body": "ok $1",}, "Bad": {"body": "${1"},}"#,
            )
            .expect("trailing commas are allowed");
        let names: Vec<_> = registry
            .get_snippets(&Some("rust".into()))
            .iter()
            .map(|snippet| snippet.name.clone())
            .collect();
        assert_eq!(names, ["Good"]);
    }

    #[test]
    fn the_json_schema_of_a_snippet_file_offers_the_snippet_fields() {
        let schema = VsSnippetsFile::generate_json_schema();
        assert_eq!(schema["type"], "object");
        assert!(schema["additionalProperties"].is_object());
        let schema = schema.to_string();
        for field in ["prefix", "body", "description"] {
            assert!(schema.contains(field), "{field}: {schema}");
        }
    }

    fn offered(
        provider: &Entity<SnippetProvider>,
        language: Option<&str>,
        cx: &mut TestAppContext,
    ) -> Vec<String> {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        provider.read_with(cx, |provider, cx| {
            provider
                .snippets_for(language.map(str::to_owned), cx)
                .iter()
                .map(|snippet| snippet.name.clone())
                .collect()
        })
    }

    async fn provider_of(
        files: serde_json::Value,
        cx: &mut TestAppContext,
    ) -> (Arc<FakeFs>, Entity<SnippetProvider>) {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree("/snippets", files).await;
        let provider = cx.update(|cx| {
            SnippetProvider::new(
                fs.clone(),
                BTreeSet::from_iter([PathBuf::from("/snippets")]),
                cx,
            )
        });
        (fs, provider)
    }

    #[gpui::test]
    async fn a_language_is_offered_its_own_global_and_extension_snippets(cx: &mut TestAppContext) {
        cx.update(|cx| {
            SnippetRegistry::init_global(cx);
            SnippetRegistry::global(cx)
                .register_snippets(Path::new("rust.json"), r#"{"Extension": {"body": "e"}}"#)
                .expect("the fixture is a snippet file");
        });
        let (_fs, provider) = provider_of(
            serde_json::json!({
                "rust.json": r#"{"Own": {"body": "r"}}"#,
                "snippets.json": r#"{"Global": {"body": "g"}}"#,
                "python.json": r#"{"Python": {"body": "p"}}"#,
            }),
            cx,
        )
        .await;

        assert_eq!(
            offered(&provider, Some("rust"), cx),
            ["Own", "Extension", "Global"]
        );
        assert_eq!(offered(&provider, Some("cobol"), cx), ["Global"]);
        assert_eq!(offered(&provider, None, cx), ["Global"]);
    }

    #[gpui::test]
    async fn deleted_snippet_file_is_no_longer_offered(cx: &mut TestAppContext) {
        let (fs, provider) = provider_of(
            serde_json::json!({ "rust.json": r#"{"Fn": {"prefix": "fn", "body": "fn $1"}}"# }),
            cx,
        )
        .await;
        assert_eq!(offered(&provider, Some("rust"), cx), ["Fn"]);

        fs.rename(
            Path::new("/snippets/rust.json"),
            Path::new("/snippets/ruby.json"),
            fs::RenameOptions::default(),
        )
        .await
        .expect("the file exists");
        assert!(offered(&provider, Some("rust"), cx).is_empty());
        assert_eq!(offered(&provider, Some("ruby"), cx), ["Fn"]);

        fs.remove_file(
            Path::new("/snippets/ruby.json"),
            fs::RemoveOptions::default(),
        )
        .await
        .expect("the file exists");
        assert!(offered(&provider, Some("ruby"), cx).is_empty());
    }
}
