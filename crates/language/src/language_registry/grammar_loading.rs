use std::{ffi::OsStr, sync::Arc};

use anyhow::{Context as _, Result, anyhow};
use futures::{Future, channel::oneshot};
use util::maybe;

use crate::with_parser;

use super::{AvailableGrammar, LanguageRegistry};

impl LanguageRegistry {
    pub(super) fn get_or_load_grammar(
        self: &Arc<Self>,
        name: Arc<str>,
    ) -> impl Future<Output = Result<tree_sitter::Language>> {
        let span = ztracing::debug_span!("get_or_load_grammar", name = &*name.clone());
        let _enter = span.enter();
        let (tx, rx) = oneshot::channel();
        let mut state = self.state.write();

        if let Some(grammar) = state.grammars.get_mut(name.as_ref()) {
            match grammar {
                AvailableGrammar::LoadFailed(error) => {
                    tx.send(Err(error.clone())).ok();
                }
                AvailableGrammar::Native(grammar) | AvailableGrammar::Loaded(_, grammar) => {
                    tx.send(Ok(grammar.clone())).ok();
                }
                AvailableGrammar::Loading(_, txs) => {
                    txs.push(tx);
                }
                AvailableGrammar::Unloaded(wasm_path) => {
                    log::trace!("start loading grammar {name:?}");
                    let this = self.clone();
                    let wasm_path = wasm_path.clone();
                    *grammar = AvailableGrammar::Loading(wasm_path.clone(), vec![tx]);
                    self.executor
                        .spawn(futures::future::lazy(move |_| {
                            let grammar_result = maybe!({
                                let wasm_bytes = std::fs::read(&wasm_path)?;
                                let grammar_name = wasm_path
                                    .file_stem()
                                    .and_then(OsStr::to_str)
                                    .context("invalid grammar filename")?;
                                anyhow::Ok(with_parser(|parser| {
                                    let Some(mut store) = parser.take_wasm_store() else {
                                        return Err(tree_sitter::WasmError {
                                            kind: tree_sitter::WasmErrorKind::Other,
                                            message: "parser has no wasm store".to_string(),
                                        });
                                    };
                                    let grammar = store.load_language(grammar_name, &wasm_bytes);
                                    if let Err(error) = parser.set_wasm_store(store) {
                                        log::error!("failed to restore wasm store: {error:?}");
                                        return Err(tree_sitter::WasmError {
                                            kind: tree_sitter::WasmErrorKind::Other,
                                            message: format!(
                                                "failed to restore wasm store: {error:?}"
                                            ),
                                        });
                                    }
                                    grammar
                                })?)
                            })
                            .map_err(Arc::new);

                            let value = match &grammar_result {
                                Ok(grammar) => AvailableGrammar::Loaded(wasm_path, grammar.clone()),
                                Err(error) => AvailableGrammar::LoadFailed(error.clone()),
                            };

                            log::trace!("finish loading grammar {name:?}");
                            let old_value = this.state.write().grammars.insert(name, value);
                            if let Some(AvailableGrammar::Loading(_, txs)) = old_value {
                                for tx in txs {
                                    tx.send(grammar_result.clone()).ok();
                                }
                            }
                        }))
                        .detach();
                }
            }
        } else {
            tx.send(Err(Arc::new(anyhow!("no such grammar {name}"))))
                .ok();
        }

        async move { rx.await?.map_err(|e| anyhow!(e)) }
    }
}
