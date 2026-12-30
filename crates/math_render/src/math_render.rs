//! Draws a TeX formula as SVG, with RaTeX and the fonts of KaTeX. The formula comes from an agent
//! and is not trusted: it is limited in length and in the size it draws.

use std::{
    collections::HashMap,
    panic::{self, AssertUnwindSafe},
    sync::Arc,
};

use anyhow::{Context as _, Result, anyhow, ensure};
use gpui::{Hsla, Rgba, SvgRenderer, SvgTextFont};
use ratex_layout::{FallbackGlyphMetrics, LayoutOptions, layout_with_fallback_metrics};
use ratex_types::{color::Color, math_style::MathStyle};

/// More than any formula a person would read.
const MAX_SOURCE_BYTES: usize = 4 * 1024;
/// A formula that draws larger than this, in pixels, is one that only wants memory.
const MAX_SIDE: f64 = 8000.;
/// The same for its whole surface, which is what the pixels cost.
const MAX_AREA: f64 = 2_000_000.;
/// Room around the glyphs, whose strokes reach over the measured box.
const PADDING: f64 = 2.;

pub struct Formula {
    pub svg: String,
    /// The size of the SVG, padding included.
    pub width: f32,
    pub height: f32,
    /// How far below the top of the SVG the baseline is.
    pub baseline: f32,
}

#[derive(Clone, Copy)]
pub struct FormulaStyle<'a> {
    /// The size of the text around it, in pixels.
    pub font_size: f32,
    pub color: Hsla,
    /// The font that measures letters the KaTeX fonts lack, such as Cyrillic ones.
    pub fallback_family: &'a str,
    /// A formula on lines of its own, with large operators and fractions.
    pub is_display: bool,
}

pub fn render(tex: &str, style: FormulaStyle, svg_renderer: &SvgRenderer) -> Result<Formula> {
    ensure!(tex.len() <= MAX_SOURCE_BYTES, "the formula is too long");
    panic::catch_unwind(AssertUnwindSafe(|| draw(tex, style, svg_renderer)))
        .map_err(|_| anyhow!("drawing the formula failed"))?
}

fn draw(tex: &str, style: FormulaStyle, svg_renderer: &SvgRenderer) -> Result<Formula> {
    let nodes = ratex_parser::parse(tex).map_err(|error| anyhow!("{error}"))?;
    let Rgba { r, g, b, a } = style.color.into();
    let options = LayoutOptions {
        style: if style.is_display {
            MathStyle::Display
        } else {
            MathStyle::Text
        },
        color: Color { r, g, b, a },
        ..LayoutOptions::default()
    };
    let metrics = fallback_metrics(tex, style, svg_renderer)?;
    let layout = layout_with_fallback_metrics(&nodes, &options, Arc::new(metrics));
    let list = ratex_layout::to_display_list(&layout);
    let font_size = f64::from(style.font_size);
    let width = list.width * font_size + 2. * PADDING;
    let height = (list.height + list.depth) * font_size + 2. * PADDING;
    ensure!(
        width > 0.
            && height > 0.
            && width <= MAX_SIDE
            && height <= MAX_SIDE
            && width * height <= MAX_AREA,
        "the formula is too large"
    );
    let svg = ratex_svg::render_to_svg(
        &list,
        &ratex_svg::SvgOptions {
            font_size,
            padding: PADDING,
            stroke_width: 1.,
            embed_glyphs: true,
            font_dir: String::new(),
        },
    );
    // RaTeX gives the size in points, and the SVG is measured in pixels.
    let svg = svg
        .replacen("pt\" height=", "\" height=", 1)
        .replacen("pt\">", "\">", 1);
    Ok(Formula {
        svg,
        width: width as f32,
        height: height as f32,
        baseline: (list.height * font_size + PADDING) as f32,
    })
}

/// The widths of the letters of `tex` that are not ASCII, in em. RaTeX would guess them.
fn fallback_metrics(
    tex: &str,
    style: FormulaStyle,
    svg_renderer: &SvgRenderer,
) -> Result<HashMap<char, FallbackGlyphMetrics>> {
    let font = SvgTextFont {
        family: style.fallback_family,
        size: 100.,
        weight: "normal",
        style: "normal",
    };
    tex.chars()
        .filter(|character| character.is_alphabetic() && !character.is_ascii())
        .map(|character| {
            let width = svg_renderer
                .measure_text_width(character.encode_utf8(&mut [0; 4]), &font)
                .context("measuring a letter")?;
            let metrics = FallbackGlyphMetrics {
                width: f64::from(width) / 100.,
                height: 0.7,
                depth: 0.2,
            };
            Ok((character, metrics))
        })
        .collect()
}

#[cfg(test)]
mod tests;
