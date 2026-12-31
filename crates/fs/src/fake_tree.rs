//! Inserting a whole tree of files into a fake filesystem, for tests.

use super::{FakeFs, Fs};
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl FakeFs {
    #[must_use]
    pub fn insert_tree<'a>(
        &'a self,
        path: impl 'a + AsRef<Path> + Send,
        tree: serde_json::Value,
    ) -> futures::future::BoxFuture<'a, ()> {
        use futures::FutureExt as _;
        use serde_json::Value::*;

        #[expect(clippy::unwrap_used, reason = "Has to return an error")]
        fn inner<'a>(
            this: &'a FakeFs,
            path: Arc<Path>,
            tree: serde_json::Value,
        ) -> futures::future::BoxFuture<'a, ()> {
            async move {
                match tree {
                    Object(map) => {
                        this.create_dir(&path).await.unwrap();
                        for (name, contents) in map {
                            let mut path = PathBuf::from(path.as_ref());
                            path.push(name);
                            this.insert_tree(&path, contents).await;
                        }
                    }
                    Null => {
                        this.create_dir(&path).await.unwrap();
                    }
                    String(contents) => {
                        this.insert_file(&path, contents.into_bytes()).await;
                    }
                    _ => {
                        panic!("JSON object must contain only objects, strings, or null");
                    }
                }
            }
            .boxed()
        }
        inner(self, Arc::from(path.as_ref()), tree)
    }

    pub fn insert_tree_from_real_fs<'a>(
        &'a self,
        path: impl 'a + AsRef<Path> + Send,
        src_path: impl 'a + AsRef<Path> + Send,
    ) -> futures::future::BoxFuture<'a, ()> {
        use futures::FutureExt as _;

        async move {
            let path = path.as_ref();
            let src_path = src_path.as_ref();
            let metadata =
                std::fs::metadata(src_path).unwrap_or_else(|error| panic!("{src_path:?}: {error}"));
            if metadata.is_file() {
                let contents =
                    std::fs::read(src_path).unwrap_or_else(|error| panic!("{src_path:?}: {error}"));
                self.insert_file(path, contents).await;
            } else {
                self.create_dir(path)
                    .await
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                let entries = std::fs::read_dir(src_path)
                    .unwrap_or_else(|error| panic!("{src_path:?}: {error}"));
                for entry in entries {
                    let entry = entry.unwrap_or_else(|error| panic!("{src_path:?}: {error}"));
                    self.insert_tree_from_real_fs(path.join(entry.file_name()), entry.path())
                        .await;
                }
            }
        }
        .boxed()
    }
}
