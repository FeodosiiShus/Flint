//! One test program for the rendered tests of `ui`, so that CI links it once. `design_pictures`
//! stays on its own, because the command that draws the pictures names it.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

mod banner_action;
mod button_link_width;
mod context_menu_names;
mod context_menu_submenu_icon;
mod dropdown;
mod floating_elements;
mod glass_pixels;
mod islands_chrome_pixels;
mod keys_on_rows;
mod list_rows;
mod pill_tab_mark;
mod popup_pixels;
mod spinner_pixels;
mod table_and_tabs;
mod table_column_drag;
mod table_column_line_pixels;
mod thread_item_menu;
mod toggles;
mod ui_standard;
mod ui_standard_sources;
