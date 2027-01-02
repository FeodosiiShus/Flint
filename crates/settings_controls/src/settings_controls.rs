//! The controls of the settings window: input and number fields, dropdowns, and pickers.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

mod action_link;
mod control_metrics;
mod dropdown;
mod font_picker;
mod icon_theme_picker;
pub mod input_field;
mod number_field;
mod section_items;
mod theme_picker;

pub use action_link::*;
pub(crate) use control_metrics::*;
pub use dropdown::*;
pub use font_picker::font_picker;
pub use icon_theme_picker::icon_theme_picker;
pub use input_field::*;
pub use number_field::*;
pub use section_items::*;
pub use theme_picker::theme_picker;
