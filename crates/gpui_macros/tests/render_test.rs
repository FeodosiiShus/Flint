#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#[test]
fn test_derive_render() {
    use gpui_macros::Render;

    #[derive(Render)]
    struct _Element;
}
