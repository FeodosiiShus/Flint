use clippy_utils::diagnostics::span_lint_and_then;
use rustc_hir::{Item, ItemKind};
use rustc_lint::{LateContext, LateLintPass};
use rustc_span::Span;

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a type with more than 20 methods, counting every inherent
    /// `impl` block in the crate together, and a trait with more than 10
    /// methods. The finding stands at the type or trait declaration, and
    /// each counted method is labelled at its name — except methods from a
    /// macro, which are counted but not labelled.
    ///
    /// ### Why is this bad?
    ///
    /// A type with that many methods usually holds several concerns at
    /// once. Moving state and its methods into a type of its own that
    /// `self` owns makes each part usable and testable on its own, and keeps
    /// the remaining methods with the state they use.
    pub TOO_MANY_METHODS,
    Allow,
    "a type with more than 20 methods, or a trait with more than 10"
}

pub(crate) struct TooManyMethods;

rustc_session::impl_lint_pass!(TooManyMethods => [TOO_MANY_METHODS]);

/// The most methods a type may have, over all its inherent `impl` blocks.
const MAX_TYPE_METHODS: usize = 20;

/// The most methods a trait may have.
const MAX_TRAIT_METHODS: usize = 10;

impl<'tcx> LateLintPass<'tcx> for TooManyMethods {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        match &item.kind {
            ItemKind::Struct(ident, _, _)
            | ItemKind::Enum(ident, _, _)
            | ItemKind::Union(ident, _, _) => {
                if is_from_macro(cx, item.span, ident.span) {
                    return;
                }
                let def_id = item.owner_id.def_id.to_def_id();
                let mut methods = Vec::new();
                for impl_id in cx.tcx.inherent_impls(def_id) {
                    collect_methods(cx, *impl_id, &mut methods);
                }
                report(
                    cx,
                    &format!("type `{}`", ident.name.as_str()),
                    ident.span,
                    &methods,
                    MAX_TYPE_METHODS,
                );
            }
            ItemKind::Trait(_, _, _, ident, ..) => {
                if is_from_macro(cx, item.span, ident.span) {
                    return;
                }
                let def_id = item.owner_id.def_id.to_def_id();
                let mut methods = Vec::new();
                collect_methods(cx, def_id, &mut methods);
                report(
                    cx,
                    &format!("trait `{}`", ident.name.as_str()),
                    ident.span,
                    &methods,
                    MAX_TRAIT_METHODS,
                );
            }
            _ => {}
        }
    }
}

/// One counted method: its name at its definition, and where that name
/// comes from a macro it still counts but carries no span to label.
struct MethodLabel {
    span: Option<Span>,
}

fn collect_methods(
    cx: &LateContext<'_>,
    container: rustc_hir::def_id::DefId,
    methods: &mut Vec<MethodLabel>,
) {
    for assoc in cx.tcx.associated_items(container).in_definition_order() {
        if !assoc.is_fn() {
            continue;
        }
        let span = assoc.ident(cx.tcx).span;
        if span.from_expansion() {
            methods.push(MethodLabel { span: None });
        } else {
            methods.push(MethodLabel { span: Some(span) });
        }
    }
}

fn report(cx: &LateContext<'_>, what: &str, span: Span, methods: &[MethodLabel], limit: usize) {
    let count = methods.len();
    if count <= limit {
        return;
    }
    let message = format!(
        "{what} has {count} methods, limit {limit}: \
         move state and its methods into a type of its own that `self` owns"
    );
    span_lint_and_then(cx, TOO_MANY_METHODS, span, message, |diagnostic| {
        for span in methods.iter().filter_map(|method| method.span) {
            diagnostic.span_label(span, "method");
        }
    });
}

fn is_from_macro(cx: &LateContext<'_>, item_span: Span, ident_span: Span) -> bool {
    ident_span.from_expansion() || item_span.in_external_macro(cx.tcx.sess.source_map())
}
