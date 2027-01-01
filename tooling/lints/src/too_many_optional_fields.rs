use clippy_utils::diagnostics::span_lint;
use clippy_utils::res::MaybeDef;
use clippy_utils::sym;
use rustc_hir::{FieldDef, Item, ItemKind, Variant};
use rustc_lint::{LateContext, LateLintPass};
use rustc_span::Span;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags structs, tuple structs and enum variants with more than 3
    /// fields of type `Option<_>`.
    ///
    /// ### Why is this bad?
    ///
    /// Each optional field multiplies the states a value can be in, and
    /// readers have to check every combination. Fields that are present
    /// or absent together belong in a type of their own, so the valid
    /// combinations are the ones that type can hold.
    ///
    /// An alias of `Option` counts too: the field type is resolved before
    /// it is compared, so `type Maybe<T> = Option<T>` is still optional.
    pub TOO_MANY_OPTIONAL_FIELDS,
    Allow,
    "a struct or enum variant with more than 3 optional fields"
}

pub(crate) struct TooManyOptionalFields;

rustc_session::impl_lint_pass!(TooManyOptionalFields => [TOO_MANY_OPTIONAL_FIELDS]);

/// The most `Option` fields a struct, tuple struct or variant may have.
const MAX_OPTIONAL_FIELDS: usize = 3;

impl<'tcx> LateLintPass<'tcx> for TooManyOptionalFields {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        match &item.kind {
            ItemKind::Struct(ident, _, data) => {
                if is_from_macro(cx, item.span, ident.span) {
                    return;
                }
                check_fields(
                    cx,
                    &format!("struct {}", ident.name.as_str()),
                    ident.span,
                    data.fields(),
                );
            }
            ItemKind::Enum(ident, _, def) => {
                if is_from_macro(cx, item.span, ident.span) {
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

fn check_variant<'tcx>(cx: &LateContext<'tcx>, enum_name: &str, variant: &Variant<'tcx>) {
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

fn check_fields<'tcx>(cx: &LateContext<'tcx>, what: &str, span: Span, fields: &[FieldDef<'tcx>]) {
    // Cheap syntactic pre-filter: a type with at most the limit fields
    // cannot have more optional fields, whatever their types are, so most
    // structs and variants never reach the type queries below.
    if fields.len() <= MAX_OPTIONAL_FIELDS {
        return;
    }
    let mut count = 0;
    for field in fields {
        if is_optional(cx, field) {
            count += 1;
            if count > MAX_OPTIONAL_FIELDS {
                break;
            }
        }
    }
    if count > MAX_OPTIONAL_FIELDS {
        span_lint(
            cx,
            TOO_MANY_OPTIONAL_FIELDS,
            span,
            format!(
                "{what} has {count} optional fields, limit {MAX_OPTIONAL_FIELDS}: \
                 group what is present or absent together into types of their own"
            ),
        );
    }
}

/// Whether the field's type is `Option<_>` once aliases are resolved.
///
/// The field type is taken from the definition with the struct's own
/// generic arguments. A field written as `Option<_>` is decided from that
/// type alone, without normalizing; only an alias, which is not an ADT
/// yet, is normalized to `Option<_>` so `type Maybe<T> = Option<T>`
/// counts, while a generic parameter does not.
fn is_optional<'tcx>(cx: &LateContext<'tcx>, field: &FieldDef<'tcx>) -> bool {
    let field_ty = cx.tcx.type_of(field.def_id).skip_binder();
    if field_ty.is_diag_item(cx, sym::Option) {
        return true;
    }
    if field_ty.ty_adt_def().is_some() {
        return false;
    }
    let normalized = cx
        .tcx
        .try_normalize_erasing_regions(cx.typing_env(), field_ty)
        .unwrap_or(field_ty);
    normalized.is_diag_item(cx, sym::Option)
}

fn is_from_macro(cx: &LateContext<'_>, item_span: Span, ident_span: Span) -> bool {
    ident_span.from_expansion() || item_span.in_external_macro(cx.tcx.sess.source_map())
}
