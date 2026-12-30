use std::{
    collections::HashMap,
    panic::{self, AssertUnwindSafe},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow};
use gpui::{SvgRenderer, SvgTextFont};
use merman::model::resources::{InputResourcePolicy, ResourceProfile};
use merman::svg::{
    DeterministicTextMeasurer, MeasurementProfileId, TextMeasurementPolicy, TextMeasurementProfile,
    TextMeasurementProfileIdentity, TextStyle,
};

use crate::MermaidTheme;

/// More than any diagram a person would read.
const MAX_SOURCE_BYTES: usize = 32 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(5);
/// Layout recurses as deep as a diagram nests, which a background thread has no room for.
const STACK_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("the diagram is too long")]
    TooLong,
    #[error("drawing the diagram failed")]
    Panicked,
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

/// Takes long, and belongs into the background.
pub fn render_to_svg(
    source: &str,
    theme: &MermaidTheme,
    svg_renderer: &SvgRenderer,
) -> Result<String, RenderError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(RenderError::TooLong);
    }
    stacker::grow(STACK_BYTES, || {
        panic::catch_unwind(AssertUnwindSafe(|| {
            render_within_limits(source, theme, svg_renderer)
        }))
    })
    .map_err(|_| RenderError::Panicked)?
    .map(without_canvas)
    .map_err(RenderError::Failed)
}

/// merman paints the background of the theme below the diagram, which would be a card where the
/// diagram stands on something else.
fn without_canvas(mut svg: String) -> String {
    let canvas = svg
        .find(r#"<g class="merman-theme-canvas""#)
        .and_then(|start| {
            let length = svg.get(start..)?.find("</g>")? + "</g>".len();
            Some(start..start + length)
        });
    if let Some(canvas) = canvas {
        svg.replace_range(canvas, "");
    }
    svg
}

fn render_within_limits(
    source: &str,
    theme: &MermaidTheme,
    svg_renderer: &SvgRenderer,
) -> Result<String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let diagram_id = format!("merman-{id}");

    let control = merman::OperationControl::new().with_deadline(TIME_LIMIT);
    let renderer = merman::Renderer::new().with_presentation_engine(
        merman::MermaidEngine::new().with_site_config(to_merman_config(theme)?),
    );
    let label_measurer = Arc::new(LabelMeasurer {
        svg_renderer: svg_renderer.clone(),
        font_family: theme.font_family.clone(),
        measurements: Mutex::new(Measurements {
            widths: HashMap::new(),
            remaining_budget: MEASUREMENT_BUDGET,
        }),
        error: OnceLock::new(),
        control: control.clone(),
    });
    let text_measurer = DeterministicTextMeasurer::default().with_width_callback({
        let label_measurer = label_measurer.clone();
        move |text, style| label_measurer.width(text, style)
    });
    let measurement_profile = TextMeasurementProfile::new(
        TextMeasurementProfileIdentity::new(MeasurementProfileId::new("flint.svg-renderer")?, "1")?,
        text_measurer,
    );
    let request = merman::SvgRequest {
        environment: merman::SvgEnvironment::deterministic()
            .with_text_measurement_policy(TextMeasurementPolicy::uniform(measurement_profile)),
        options: merman::svg::SvgRenderOptions {
            diagram_id: Some(diagram_id),
            ..merman::svg::SvgRenderOptions::default()
        },
        pipeline: Some(merman::svg::SvgPipeline::resvg_safe()),
        ..merman::SvgRequest::default()
    }
    .with_native_theme(theme.selection()?);

    let resources = InputResourcePolicy::for_profile(ResourceProfile::Constrained);
    let output = renderer.render_svg_data(
        merman::RenderRequest::svg(source, control, request).with_resource_policy(resources),
    );
    if let Some(error) = label_measurer.error.get() {
        return Err(anyhow!("failed to measure mermaid text: {error}"));
    }
    output
        .context("merman render failed")?
        .context("merman found no diagram")
}

const MEASUREMENT_BUDGET: usize = 2 << 20;

struct LabelMeasurer {
    svg_renderer: SvgRenderer,
    font_family: String,
    measurements: Mutex<Measurements>,
    error: OnceLock<String>,
    control: merman::OperationControl,
}

#[derive(PartialEq, Eq, Hash)]
struct FontKey {
    family: String,
    size_bits: u32,
    weight: String,
    style: String,
}

struct Measurements {
    widths: HashMap<FontKey, HashMap<String, f64>>,
    remaining_budget: usize,
}

impl LabelMeasurer {
    fn width(&self, text: &str, style: &TextStyle) -> f64 {
        if self.error.get().is_some() {
            return 0.0;
        }
        let font = SvgTextFont {
            family: style
                .font_family
                .as_deref()
                .filter(|family| !family.is_empty())
                .unwrap_or(&self.font_family),
            size: style.font_size as f32,
            weight: style.font_weight.as_deref().unwrap_or("normal"),
            style: style.font_style.as_deref().unwrap_or("normal"),
        };
        let mut measurements = self
            .measurements
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Measurements {
            widths,
            remaining_budget,
        } = &mut *measurements;
        let widths = widths
            .entry(FontKey {
                family: font.family.to_owned(),
                size_bits: font.size.to_bits(),
                weight: font.weight.to_owned(),
                style: font.style.to_owned(),
            })
            .or_default();
        if let Some(width) = widths.get(text) {
            return *width;
        }
        let Some(budget_after_measurement) = remaining_budget.checked_sub(measurement_cost(text))
        else {
            return self.fail("the diagram has too much text".to_string());
        };
        *remaining_budget = budget_after_measurement;
        let width = match self.svg_renderer.measure_text_width(text, &font) {
            Ok(width) => f64::from(width),
            Err(error) => return self.fail(error.to_string()),
        };
        widths.insert(text.to_owned(), width);
        width
    }

    fn fail(&self, error: String) -> f64 {
        self.error.get_or_init(|| error);
        self.control.cancel();
        0.0
    }
}

fn measurement_cost(text: &str) -> usize {
    let len = text.len();
    64 + len + len.saturating_mul(len) / 4096
}

fn to_merman_config(theme: &MermaidTheme) -> Result<merman::SourcePresentationConfig> {
    let mut secure_keys = merman::default_site_config()
        .as_value()
        .get("secure")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .context("merman has no default secure keys")?;
    secure_keys.extend(["themeVariables", "fontSize"].map(serde_json::Value::from));

    Ok(merman::SourcePresentationConfig::from_value(
        serde_json::json!({
            "look": "classic",
            "secure": secure_keys,
            "fontFamily": theme.font_family,
            // resvg can't rasterize HTML `<foreignObject>` labels, so merman's
            // raster-safe pipeline replaces them with wrapped native SVG text.
            "htmlLabels": true,
            "flowchart": {
                "htmlLabels": true,
                "padding": 16,
                "wrappingWidth": 200,
                "minNodeWidth": 0,
            },
            "state": {
                "wrappingWidth": 200,
                "minNodeWidth": 0,
            },
        }),
    ))
}
