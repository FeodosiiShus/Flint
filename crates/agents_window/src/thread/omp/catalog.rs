use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui::{AppContext as _, Context, SharedString};
use serde_json::Value;
use util::ResultExt as _;

use super::{super::AgentThread, offered_provider};

#[derive(Debug, Clone, PartialEq)]
pub struct CatalogModel {
    pub selector: SharedString,
    pub name: SharedString,
    pub provider: &'static str,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub reasoning: Option<bool>,
    /// The reasoning efforts the model can be asked for, weakest first.
    pub efforts: Vec<SharedString>,
    pub vision: Option<bool>,
    pub input_price: Option<f64>,
    pub output_price: Option<f64>,
}

pub fn parse_models(output: &str) -> Result<Vec<CatalogModel>> {
    let response: Value =
        serde_json::from_str(output.trim()).context("reading omp's list of models")?;
    let models = response
        .get("models")
        .and_then(Value::as_array)
        .context("omp's list of models has no `models`")?;
    Ok(models.iter().filter_map(parse_model).collect())
}

fn parse_model(model: &Value) -> Option<CatalogModel> {
    let text = |key: &str| {
        model
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    if text("kind").is_some_and(|kind| kind != "chat") {
        return None;
    }
    let selector: SharedString = match text("selector") {
        Some(selector) => selector.to_string().into(),
        None => format!("{}/{}", text("provider")?, text("id")?).into(),
    };
    let provider = offered_provider(&selector)?;
    let name = text("name")
        .or_else(|| text("id"))
        .map(|name| SharedString::from(name.to_string()))
        .unwrap_or_else(|| selector.clone());
    let price_is_known = text("pricingStatus") != Some("unknown");
    let price = |key: &str| {
        model
            .get("cost")
            .filter(|_| price_is_known)
            .and_then(|cost| cost.get(key))
            .and_then(Value::as_f64)
    };
    let count = |key: &str| {
        model
            .get(key)
            .and_then(Value::as_u64)
            .filter(|count| *count > 0)
    };
    Some(CatalogModel {
        name,
        provider,
        context_window: count("contextWindow"),
        max_tokens: count("maxTokens"),
        reasoning: model.get("reasoning").and_then(Value::as_bool),
        efforts: model
            .get("thinking")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|effort| effort.as_str().map(|effort| effort.to_string().into()))
            .collect(),
        vision: model
            .get("input")
            .and_then(Value::as_array)
            .map(|inputs| inputs.iter().any(|input| input.as_str() == Some("image"))),
        input_price: price("input"),
        output_price: price("output"),
        selector,
    })
}

impl AgentThread {
    pub fn load_omp_catalog(&mut self, cx: &mut Context<Self>) {
        if self.omp.catalog.is_some() || self.omp.catalog_loading {
            return;
        }
        let Some(cli) = self.omp.cli.clone() else {
            return;
        };
        self.omp.catalog_loading = true;
        self.omp.catalog_error = None;
        let listing = cli.run(vec!["models".into(), "--json".into()]);
        cx.spawn(async move |this, cx| {
            let listing = listing.await;
            let catalog = cx
                .background_spawn(async move {
                    anyhow::Ok(Arc::<[CatalogModel]>::from(parse_models(&listing?)?))
                })
                .await;
            this.update(cx, |this, cx| {
                this.omp.catalog_loading = false;
                match catalog {
                    Ok(catalog) => this.omp.catalog = Some(catalog),
                    Err(error) => {
                        this.omp.catalog_error =
                            Some(format!("Could not list omp's models: {error:#}").into())
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }
}
