use clippy_utils::diagnostics::span_lint;
use rustc_hir::attrs::ReprAttr;
use rustc_hir::{FieldDef, HirId, Item, ItemKind, Variant, find_attr};
use rustc_lint::{LateContext, LateLintPass};
use rustc_span::Span;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags structs, tuple structs and enum variants with more than 10
    /// fields.
    ///
    /// ### Why is this bad?
    ///
    /// A type with that many fields usually holds several concerns at once.
    /// Grouping what belongs together into types of their own makes each
    /// part usable and testable on its own, and keeps constructors and
    /// updates from having to mention every field.
    ///
    /// `#[repr(C)]` types whose layout an operating system or a shader
    /// dictates cannot be grouped, so they stand in
    /// `REPR_C_EXCEPTIONS` by name, with the reason. Every other
    /// `#[repr(C)]` type in the workspace has at most 10 fields today; one
    /// that grows past the limit is reported, so adding it to the list is
    /// a deliberate choice.
    pub TOO_MANY_FIELDS,
    Allow,
    "a struct or enum variant with more than 10 fields"
}

pub(crate) struct TooManyFields;

rustc_session::impl_lint_pass!(TooManyFields => [TOO_MANY_FIELDS]);

/// The most fields a struct, tuple struct or variant may have.
const MAX_FIELDS: usize = 10;

/// `#[repr(C)]` types over the limit whose layout is dictated from outside,
/// named so they are not reported. Add a name here only with the reason its
/// layout cannot change.
///
/// * `RusageInfoV4Prefix` mirrors the macOS `rusage_info_v4` struct that
///   `proc_pid_rusage` writes into; the kernel defines every field and
///   their order.
const REPR_C_EXCEPTIONS: &[&str] = &["RusageInfoV4Prefix"];

impl<'tcx> LateLintPass<'tcx> for TooManyFields {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        match &item.kind {
            ItemKind::Struct(ident, _, data) => {
                if is_from_macro(cx, item.span, ident.span) {
                    return;
                }
                let exempt = has_c_repr(cx, item.hir_id())
                    && REPR_C_EXCEPTIONS.contains(&ident.name.as_str());
                if !exempt {
                    check_fields(
                        cx,
                        &format!("struct {}", ident.name.as_str()),
                        ident.span,
                        data.fields(),
                    );
                }
            }
            ItemKind::Enum(ident, _, def) => {
                if is_from_macro(cx, item.span, ident.span) {
                    return;
                }
                let exempt = has_c_repr(cx, item.hir_id())
                    && REPR_C_EXCEPTIONS.contains(&ident.name.as_str());
                if exempt {
                    return;
                }
                for variant in def.variants {
                    check_variant(cx, ident.name.as_str(), variant);
                }
            }
            _ => {}
        }
    }
}

fn check_variant(cx: &LateContext<'_>, enum_name: &str, variant: &Variant<'_>) {
    if variant.ident.span.from_expansion() {
        return;
    }
    check_fields(
        cx,
        &format!("variant {enum_name}::{}", variant.ident.name.as_str()),
        variant.ident.span,
        variant.data.fields(),
    );
}

fn check_fields(cx: &LateContext<'_>, what: &str, span: Span, fields: &[FieldDef<'_>]) {
    let count = fields.len();
    if count > MAX_FIELDS {
        span_lint(
            cx,
            TOO_MANY_FIELDS,
            span,
            format!(
                "{what} has {count} fields, limit {MAX_FIELDS}: \
                 group what belongs together into types of their own"
            ),
        );
    }
}

fn is_from_macro(cx: &LateContext<'_>, item_span: Span, ident_span: Span) -> bool {
    ident_span.from_expansion() || item_span.in_external_macro(cx.tcx.sess.source_map())
}

fn has_c_repr(cx: &LateContext<'_>, hir_id: HirId) -> bool {
    find_attr!(
        cx.tcx.hir_attrs(hir_id),
        Repr { reprs, .. } if reprs.iter().any(|(attr, _)| *attr == ReprAttr::ReprC)
    )
}
