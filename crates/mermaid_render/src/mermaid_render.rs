//! Draws Mermaid diagrams as SVG with the colors and the font of the app. Adapted from Zed's
//! `mermaid_render` crate (GPL-3.0-or-later).
//!
//! The source comes from an agent and is not trusted: it is limited in size and in time, its
//! `init` directive cannot restyle the diagram, and whoever draws the SVG does so with a parser
//! that reads no files.

mod render;

use anyhow::Result;
use gpui::{Hsla, Rgba};
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};

pub use render::{RenderError, render_to_svg};

#[derive(Debug, Clone, PartialEq)]
pub struct MermaidTheme {
    pub dark_mode: bool,
    pub font_family: String,
    /// The size of labels, in pixels.
    pub font_size: f32,
    pub background: Hsla,
    pub surface: Hsla,
    pub container: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub accents: [Hsla; 8],
}

impl MermaidTheme {
    fn selection(&self) -> Result<ThemeSelection> {
        let appearance = if self.dark_mode {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        // Theme v2 accepts up to eight family names, each at most 64 characters.
        let mut fonts: Vec<_> = self
            .font_family
            .split(',')
            .map(|name| name.trim().trim_matches(['"', '\'']))
            .filter(|name| {
                !name.is_empty()
                    && name.chars().count() <= 64
                    && !name.chars().any(char::is_control)
            })
            .take(7)
            .collect();
        if fonts.is_empty() {
            fonts.push("system-ui");
        }
        fonts.push("sans-serif");

        let accents = self.accents.map(hex);
        let document = serde_json::json!({
            "schema_version": 2,
            "seed": {
                "canvas": hex(self.background),
                "surface": hex(self.surface),
                "ink": hex(self.text),
                "accent": hex(self.accents[0]),
                "warn": hex(self.warning),
                "danger": hex(self.error),
            },
            "roles": {
                "surface.node": hex(self.surface),
                "surface.emphasis": hex(self.surface),
                "surface.container": hex(self.container),
                "stroke.border": hex(self.border),
                "text.primary": hex(self.text),
            },
            "typography": {
                "sans": fonts,
                "code_family": "sans",
                "base_size_px": self.font_size,
                "title_weight": 700,
            },
            "form": { "edge_label_bg": "canvas" },
            "appearances": {
                (appearance.as_str()): {
                    "data": { "ink": accents, "fill": accents, "fill_ink": "auto" },
                },
            },
            "overrides": [{
                "families": ["mindmap", "kanban"],
                "node_ordinal_palette": true,
            }],
        });
        let theme = ThemeCompiler::new()
            // Keep the theme's series fills, but let Merman adjust low-contrast strokes.
            // For example, Ayu Light's yellow is only 1.89:1 against its canvas.
            .with_auto_fix_contrast(true)
            .compile(&serde_json::from_value(document)?, Some(appearance))?;
        Ok(ThemeSelection::compiled(theme))
    }
}

/// `color` as SVG and CSS write it, with the alpha only where there is one.
pub fn hex(color: Hsla) -> String {
    let Rgba { r, g, b, a } = color.into();
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
    let mut hex = format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b));
    if byte(a) < u8::MAX {
        hex.push_str(&format!("{:02x}", byte(a)));
    }
    hex
}

/// `svg` of the size `width` by `height` on `background`, `scale` times as large. A viewer that
/// draws a picture at its own size shows it sharp this way.
pub fn on_background(svg: &str, width: f32, height: f32, scale: f32, background: Hsla) -> String {
    let body = svg.find("<svg").map_or(svg, |start| &svg[start..]);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {width} {height}"><rect width="{width}" height="{height}" fill="{}"/>{body}</svg>"#,
        width * scale,
        height * scale,
        hex(background),
    )
}

#[cfg(test)]
mod tests;
