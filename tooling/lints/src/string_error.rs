use clippy_utils::diagnostics::span_lint;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::{
    FnDecl, FnRetTy, GenericArg, GenericBound, ImplItem, ImplItemKind, Item, ItemKind, Path,
    PathSegment, QPath, TraitItem, TraitItemKind, Ty, TyKind,
};
use rustc_lint::{LateContext, LateLintPass};

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `Result<_, String>` and `Result<_, &str>` in the signature of a
    /// function, method or trait method, or in a type alias.
    ///
    /// ### Why is this bad?
    ///
    /// A string error carries no structure: the caller cannot tell the cases
    /// apart without reading the message, and cannot recover a cause that
    /// was flattened into text. Where the caller distinguishes cases, an
    /// error enum with `thiserror` says which case happened; otherwise
    /// `anyhow::Result` with `.context(..)` keeps the cause and adds the
    /// context where it is known.
    ///
    /// The implementation of a trait method is not reported: its signature
    /// is the trait's, and the trait method itself is reported instead.
    pub STRING_ERROR,
    Allow,
    "`Result` with a `String` or `&str` error type"
}

pub(crate) struct StringError;

rustc_session::impl_lint_pass!(StringError => [STRING_ERROR]);

impl<'tcx> LateLintPass<'tcx> for StringError {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        match &item.kind {
            ItemKind::Fn { sig, .. } => check_decl(cx, &sig.decl),
            ItemKind::TyAlias(_, _, ty) => check_ty(cx, ty),
            _ => {}
        }
    }

    fn check_impl_item(&mut self, cx: &LateContext<'tcx>, impl_item: &'tcx ImplItem<'tcx>) {
        match &impl_item.kind {
            ImplItemKind::Fn(sig, _) if !is_trait_impl(cx, impl_item) => {
                check_decl(cx, &sig.decl);
            }
            ImplItemKind::Type(ty) => check_ty(cx, ty),
            _ => {}
        }
    }

    fn check_trait_item(&mut self, cx: &LateContext<'tcx>, trait_item: &'tcx TraitItem<'tcx>) {
        match &trait_item.kind {
            TraitItemKind::Fn(sig, _) => check_decl(cx, &sig.decl),
            TraitItemKind::Type(_, Some(ty)) => check_ty(cx, ty),
            _ => {}
        }
    }
}

fn is_trait_impl(cx: &LateContext<'_>, impl_item: &ImplItem<'_>) -> bool {
    cx.tcx
        .trait_item_of(impl_item.owner_id.def_id.to_def_id())
        .is_some()
}

fn check_decl(cx: &LateContext<'_>, decl: &FnDecl<'_>) {
    for input in decl.inputs {
        check_ty(cx, input);
    }
    if let FnRetTy::Return(ty) = &decl.output {
        check_ty(cx, ty);
    }
}

fn check_path_ty(cx: &LateContext<'_>, ty: &Ty<'_>, qpath: &QPath<'_>) {
    check_result_path(cx, ty, qpath);
    if let QPath::Resolved(self_ty, _) = qpath
        && let Some(self_ty) = self_ty
    {
        check_ty(cx, self_ty);
    }
    for arg in qpath_type_args(qpath) {
        check_ty(cx, arg);
    }
    for arg in qpath_constraint_tys(qpath) {
        check_ty(cx, arg);
    }
}

fn check_bounds(cx: &LateContext<'_>, bounds: &[GenericBound<'_>]) {
    for bound in bounds {
        match bound {
            GenericBound::Trait(poly) => {
                for arg in path_type_args(&poly.trait_ref.path) {
                    check_ty(cx, arg);
                }
            }
            GenericBound::Outlives(_) | GenericBound::Use(..) => {}
        }
    }
}

fn check_ty(cx: &LateContext<'_>, ty: &Ty<'_>) {
    if ty.span.from_expansion() {
        return;
    }
    match &ty.kind {
        TyKind::Path(qpath) => check_path_ty(cx, ty, qpath),
        TyKind::FnPtr(ptr) => check_decl(cx, &ptr.decl),
        TyKind::TraitObject(bounds, _) => check_trait_bounds(cx, bounds),
        _ => check_inner_ty(cx, ty),
    }
}

fn check_inner_ty(cx: &LateContext<'_>, ty: &Ty<'_>) {
    match &ty.kind {
        TyKind::Tup(elements) => check_each(cx, elements.iter()),
        TyKind::Ref(_, inner) => check_ty(cx, inner.ty),
        TyKind::Ptr(inner) => check_ty(cx, inner.ty),
        TyKind::Slice(inner) => check_ty(cx, inner),
        TyKind::Array(inner, _) => check_ty(cx, inner),
        _ => check_bound_ty(cx, ty),
    }
}

fn check_bound_ty(cx: &LateContext<'_>, ty: &Ty<'_>) {
    match &ty.kind {
        TyKind::OpaqueDef(opaque) => check_bounds(cx, opaque.bounds),
        TyKind::TraitAscription(bounds) => check_bounds(cx, bounds),
        TyKind::UnsafeBinder(binder) => check_ty(cx, binder.inner_ty),
        TyKind::Pat(inner, _) => check_ty(cx, inner),
        _ => {}
    }
}

fn check_each<'a>(cx: &LateContext<'_>, tys: impl IntoIterator<Item = &'a Ty<'a>>) {
    for ty in tys {
        check_ty(cx, ty);
    }
}

fn check_trait_bounds(cx: &LateContext<'_>, bounds: &[rustc_hir::PolyTraitRef<'_>]) {
    for bound in bounds {
        for arg in path_type_args(&bound.trait_ref.path) {
            check_ty(cx, arg);
        }
    }
}

fn check_result_path(cx: &LateContext<'_>, ty: &Ty<'_>, qpath: &QPath<'_>) {
    if !is_core_result(cx, qpath, ty.hir_id) {
        return;
    }
    let Some(error) = qpath_type_args(qpath).nth(1) else {
        return;
    };
    if is_string_error(cx, error) {
        span_lint(
            cx,
            STRING_ERROR,
            ty.span,
            "this `Result` has a string error type: use an error enum with `thiserror` \
             where the caller distinguishes cases, otherwise `anyhow::Result` with `.context(..)`",
        );
    }
}

fn is_core_result(cx: &LateContext<'_>, qpath: &QPath<'_>, hir_id: rustc_hir::HirId) -> bool {
    let Res::Def(_, def_id) = cx.qpath_res(qpath, hir_id) else {
        return false;
    };
    matches!(
        cx.tcx.def_path_str(def_id).as_str(),
        "core::result::Result" | "std::result::Result" | "alloc::result::Result"
    )
}

fn segment_of<'a>(qpath: &'a QPath<'a>) -> Option<&'a PathSegment<'a>> {
    match qpath {
        QPath::Resolved(_, path) => path.segments.last(),
        QPath::TypeRelative(_, segment) => Some(segment),
    }
}

fn qpath_type_args<'a>(qpath: &'a QPath<'a>) -> impl Iterator<Item = &'a Ty<'a>> + 'a {
    segment_of(qpath)
        .and_then(|segment| segment.args)
        .map(|args| args.args.iter())
        .into_iter()
        .flatten()
        .filter_map(|arg| match arg {
            GenericArg::Type(ty) => Some(ty.as_unambig_ty()),
            _ => None,
        })
}

fn path_type_args<'a>(path: &'a Path<'a>) -> impl Iterator<Item = &'a Ty<'a>> + 'a {
    path.segments
        .iter()
        .filter_map(|segment| segment.args)
        .flat_map(|args| args.args.iter())
        .filter_map(|arg| match arg {
            GenericArg::Type(ty) => Some(ty.as_unambig_ty()),
            _ => None,
        })
}

fn qpath_constraint_tys<'a>(qpath: &'a QPath<'a>) -> impl Iterator<Item = &'a Ty<'a>> + 'a {
    segment_of(qpath)
        .and_then(|segment| segment.args)
        .map(|args| args.constraints.iter())
        .into_iter()
        .flatten()
        .filter_map(|constraint| constraint.ty())
}

fn is_string_error(cx: &LateContext<'_>, ty: &Ty<'_>) -> bool {
    match &ty.kind {
        TyKind::Ref(_, inner) => is_str_ty(cx, inner.ty),
        TyKind::Path(qpath) => {
            is_std_string(cx, qpath, ty.hir_id)
                || resolved_is_string(cx, ty)
                || resolved_is_str(cx, ty)
        }
        _ => resolved_is_string(cx, ty) || resolved_is_str(cx, ty),
    }
}

fn is_str_ty(cx: &LateContext<'_>, ty: &Ty<'_>) -> bool {
    matches!(&ty.kind, TyKind::Path(QPath::Resolved(_, path)) if path.segments.last().is_some_and(|s| s.ident.name.as_str() == "str"))
        || resolved_is_str(cx, ty)
}

fn is_std_string(cx: &LateContext<'_>, qpath: &QPath<'_>, hir_id: rustc_hir::HirId) -> bool {
    let Res::Def(_, def_id) = cx.qpath_res(qpath, hir_id) else {
        return false;
    };
    matches!(
        cx.tcx.def_path_str(def_id).as_str(),
        "alloc::string::String" | "std::string::String"
    )
}

fn resolved_is_string(cx: &LateContext<'_>, ty: &Ty<'_>) -> bool {
    definition_ty(cx, ty).is_some_and(|mid| {
        mid.peel_refs().ty_adt_def().is_some_and(|adt| {
            matches!(
                cx.tcx.def_path_str(adt.did()).as_str(),
                "alloc::string::String" | "std::string::String"
            )
        })
    })
}

fn resolved_is_str(cx: &LateContext<'_>, ty: &Ty<'_>) -> bool {
    definition_ty(cx, ty).is_some_and(|mid| mid.peel_refs().is_str())
}

/// The type a path in a signature resolves to, without a body context:
/// for a type alias, its definition; for anything else, `None`.
fn definition_ty<'tcx>(cx: &LateContext<'tcx>, ty: &Ty<'_>) -> Option<rustc_middle::ty::Ty<'tcx>> {
    let TyKind::Path(qpath) = &ty.kind else {
        return None;
    };
    let Res::Def(DefKind::TyAlias, def_id) = cx.qpath_res(qpath, ty.hir_id) else {
        return None;
    };
    let alias_ty = cx.tcx.type_of(def_id).skip_binder();
    Some(
        cx.tcx
            .try_normalize_erasing_regions(cx.typing_env(), alias_ty)
            .unwrap_or(alias_ty),
    )
}
