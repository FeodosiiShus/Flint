#![feature(rustc_private)]
#![warn(unused_extern_crates)]

extern crate rustc_abi;
extern crate rustc_ast;
extern crate rustc_errors;
extern crate rustc_hir;
extern crate rustc_lint;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

use clippy_utils::diagnostics::{span_lint_and_help, span_lint_and_then};
use clippy_utils::is_def_id_trait_method;
use clippy_utils::source::snippet_opt;
use rustc_ast::ast::LitKind;
use rustc_errors::Applicability;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::def_id::DefId;
use rustc_hir::intravisit::{Visitor, walk_expr};
use rustc_hir::{
    Closure, ClosureKind, CoroutineDesugaring, CoroutineKind, CoroutineSource, Expr, ExprKind,
    HirId, MatchSource, Node, YieldSource,
};
use rustc_lint::{LateContext, LateLintPass};
use rustc_middle::hir::nested_filter;
use rustc_middle::ty::Ty;
use rustc_span::Span;

mod blocking_io_on_foreground;
mod disguised_indexing;
mod entity_update_in_render;
mod fixed_wait_deadline;
mod fixed_wait_in_test;
mod fixed_wait_measured;
mod fixed_wait_polling;
mod fixed_wait_producer;
mod lost_error;
mod map_lookup_then_insert;
mod notify_in_render;
mod owned_string_into_shared;
mod render_helpers;
mod string_error;
mod string_state;
mod too_many_fields;
mod too_many_methods;
mod too_many_optional_fields;
mod too_many_parameters;
mod update_inside_own_update;

use blocking_io_on_foreground::BLOCKING_IO_ON_FOREGROUND;
use disguised_indexing::DISGUISED_INDEXING;
use entity_update_in_render::ENTITY_UPDATE_IN_RENDER;
use fixed_wait_in_test::FIXED_WAIT_IN_TEST;
use lost_error::LOST_ERROR;
use map_lookup_then_insert::MAP_LOOKUP_THEN_INSERT;
use notify_in_render::NOTIFY_IN_RENDER;
use owned_string_into_shared::OWNED_STRING_INTO_SHARED;
use string_error::STRING_ERROR;
use string_state::STRING_STATE;
use too_many_fields::TOO_MANY_FIELDS;
use too_many_methods::TOO_MANY_METHODS;
use too_many_optional_fields::TOO_MANY_OPTIONAL_FIELDS;
use too_many_parameters::TOO_MANY_PARAMETERS;
use update_inside_own_update::UPDATE_INSIDE_OWN_UPDATE;

// ---------------------------------------------------------------------------
// Boilerplate: export the dylint ABI version symbol.
// ---------------------------------------------------------------------------
dylint_linting::dylint_library!();

// ---------------------------------------------------------------------------
// Registration: a single entry point that hands both lints to the compiler.
// ---------------------------------------------------------------------------
#[allow(clippy::no_mangle_with_rust_abi)]
#[unsafe(no_mangle)]
pub fn register_lints(sess: &rustc_session::Session, lint_store: &mut rustc_lint::LintStore) {
    dylint_linting::init_config(sess);
    // The length of files is checked by loq now (loq.toml). Older files still name these lints. The
    // names stay known, so a `forbid` is accepted, and an `expect` only warns that it is unfulfilled.
    lint_store.register_ignored("file_too_long");
    lint_store.register_ignored("file_longer_than_expected");
    lint_store.register_lints(&[
        SHARED_STRING_FROM_STR_LITERAL,
        ASYNC_BLOCK_WITHOUT_AWAIT,
        BLOCKING_IO_ON_FOREGROUND,
        DISGUISED_INDEXING,
        ENTITY_UPDATE_IN_RENDER,
        FIXED_WAIT_IN_TEST,
        LOST_ERROR,
        MAP_LOOKUP_THEN_INSERT,
        NOTIFY_IN_RENDER,
        OWNED_STRING_INTO_SHARED,
        STRING_ERROR,
        STRING_STATE,
        TOO_MANY_FIELDS,
        TOO_MANY_METHODS,
        TOO_MANY_OPTIONAL_FIELDS,
        TOO_MANY_PARAMETERS,
        UPDATE_INSIDE_OWN_UPDATE,
    ]);
    lint_store.register_late_pass(|_| Box::new(SharedStringFromStrLiteral));
    lint_store.register_late_pass(|_| Box::new(AsyncBlockWithoutAwait));
    lint_store.register_late_pass(|_| Box::new(blocking_io_on_foreground::BlockingIoOnForeground));
    lint_store.register_late_pass(|_| Box::new(disguised_indexing::DisguisedIndexing));
    lint_store.register_late_pass(|_| Box::new(entity_update_in_render::EntityUpdateInRender));
    lint_store.register_late_pass(|_| Box::new(fixed_wait_in_test::FixedWaitInTest::new()));
    lint_store.register_late_pass(|_| Box::new(lost_error::LostError::new()));
    lint_store.register_late_pass(|_| Box::new(map_lookup_then_insert::MapLookupThenInsert));
    lint_store.register_late_pass(|_| Box::new(notify_in_render::NotifyInRender));
    lint_store.register_late_pass(|_| Box::new(owned_string_into_shared::OwnedStringIntoShared));
    lint_store.register_late_pass(|_| Box::new(string_error::StringError));
    lint_store.register_late_pass(|_| Box::new(string_state::StringState));
    lint_store.register_late_pass(|_| Box::new(too_many_fields::TooManyFields));
    lint_store.register_late_pass(|_| Box::new(too_many_methods::TooManyMethods));
    lint_store.register_late_pass(|_| Box::new(too_many_optional_fields::TooManyOptionalFields));
    lint_store.register_late_pass(|_| Box::new(too_many_parameters::TooManyParameters));
    lint_store
        .register_late_pass(|_| Box::new(update_inside_own_update::UpdateInsideOwnUpdate::new()));
}

// ===========================================================================
// Lint A — SHARED_STRING_FROM_STR_LITERAL
// ===========================================================================

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `gpui::SharedString` values constructed from a string literal
    /// longer than 23 bytes by any path other than
    /// `SharedString::new_static`.
    ///
    /// ### Why is this bad?
    ///
    /// `SharedString` wraps a `SmolStr`. For a literal longer than 23 bytes,
    /// `SmolStr::from` allocates a fresh `Arc<str>` on the heap on every call.
    /// `SharedString::new_static` stores the `'static` pointer directly
    /// instead. Shorter literals are stored inline, so they are left alone.
    ///
    /// This lint fires on `SharedString::from("…")`, `SharedString::new("…")`,
    /// `<SharedString as From<_>>::from("…")`, and `"…".into()` whose inferred
    /// target type is `SharedString`, when the literal exceeds 23 bytes. It
    /// does not fire on `SharedString::new_static(…)`.
    ///
    /// ### Example
    ///
    /// ```ignore
    /// let s: SharedString = SharedString::from("Right-click for more options");
    /// ```
    ///
    /// Use instead:
    ///
    /// ```ignore
    /// let s = SharedString::new_static("Right-click for more options");
    /// ```
    pub SHARED_STRING_FROM_STR_LITERAL,
    Warn,
    "constructing a `SharedString` from a string literal via a copying/allocating path"
}

rustc_session::declare_lint_pass!(SharedStringFromStrLiteral => [SHARED_STRING_FROM_STR_LITERAL]);

/// Maximum number of bytes that `SmolStr` (and therefore `SharedString`) can
/// store inline on 64-bit targets. Literals larger than this trigger an
/// `Arc<str>` allocation on every conversion.
///
/// Source: `smol_str` v0.3's `INLINE_CAP`. See
/// <https://docs.rs/smol_str/0.3.6/smol_str/>.
const SMOL_STR_INLINE_CAP: usize = 23;

impl<'tcx> LateLintPass<'tcx> for SharedStringFromStrLiteral {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        // Do not descend into macro-expanded code: we'd be suggesting edits to
        // spans the user cannot actually touch.
        if expr.span.from_expansion() || cx.tcx.sess.is_test_crate() {
            return;
        }

        let ty = cx.typeck_results().expr_ty(expr);
        if !is_shared_string(cx, ty) {
            return;
        }

        let Some(literal) = extract_literal_source(cx, expr) else {
            return;
        };

        if literal.contents.len() <= SMOL_STR_INLINE_CAP {
            return;
        }

        emit_shared_string(cx, expr.span, literal);
    }
}

/// A string literal the user wrote and that we are confident we can replace.
struct LiteralSource {
    /// The literal's decoded contents.
    contents: String,
    /// The span of the full expression that should be replaced (e.g. the whole
    /// `SharedString::from("x")` call), not just the literal token.
    replace_span: Span,
}

fn extract_literal_source<'tcx>(
    cx: &LateContext<'tcx>,
    expr: &'tcx Expr<'tcx>,
) -> Option<LiteralSource> {
    match &expr.kind {
        // `SharedString::from(lit)`, `SharedString::new(lit)`, or any other
        // associated/trait function resolving onto `SharedString` with a
        // single string-literal argument.
        ExprKind::Call(func, [arg]) => {
            let def_id = call_def_id(cx, func)?;
            if !is_interesting_shared_string_constructor(cx, def_id) {
                return None;
            }
            let contents = str_literal_contents(arg)?;
            Some(LiteralSource {
                contents,
                replace_span: expr.span,
            })
        }

        // `lit.into()` where the target type is `SharedString`.
        ExprKind::MethodCall(path_seg, receiver, [], _)
            if path_seg.ident.name.as_str() == "into" =>
        {
            let contents = str_literal_contents(receiver)?;
            Some(LiteralSource {
                contents,
                replace_span: expr.span,
            })
        }

        _ => None,
    }
}

/// Extract the contents of a string literal expression, peeling through a
/// single layer of reference if the user wrote `&"lit"`.
fn str_literal_contents<'tcx>(expr: &'tcx Expr<'tcx>) -> Option<String> {
    let inner = match &expr.kind {
        ExprKind::AddrOf(_, _, inner) => *inner,
        _ => expr,
    };
    if let ExprKind::Lit(lit) = &inner.kind
        && let LitKind::Str(sym, _) = lit.node
    {
        Some(sym.as_str().to_owned())
    } else {
        None
    }
}

/// Returns the `DefId` of the function being called, if `func` is a direct
/// path to a function or associated function. This handles both
/// `Type::method(...)` syntax (including type-relative paths that resolve
/// through `typeck_results`) and free-function paths.
fn call_def_id<'tcx>(cx: &LateContext<'tcx>, func: &'tcx Expr<'tcx>) -> Option<DefId> {
    let ExprKind::Path(qpath) = &func.kind else {
        return None;
    };
    match cx.qpath_res(qpath, func.hir_id) {
        Res::Def(DefKind::Fn | DefKind::AssocFn, def_id) => Some(def_id),
        _ => None,
    }
}

/// True if `def_id` names a `SharedString` constructor that we treat as a
/// wasteful alternative to `SharedString::new_static` when passed a string
/// literal.
///
/// This covers two distinct resolutions rustc produces for these call sites:
///
/// * `SharedString::new("x")` resolves to the inherent associated function
///   on `impl SharedString`. The impl's `Self` type is `SharedString`.
/// * `SharedString::from("x")` resolves to the trait method
///   `core::convert::From::from`. The impl is not recorded on the `def_id`
///   itself; we instead verify the enclosing trait is `From` and rely on the
///   caller having already checked that the call's result type is
///   `SharedString`.
///
/// `SharedString::new_static` is explicitly exempted because it is the
/// preferred alternative.
fn is_interesting_shared_string_constructor(cx: &LateContext<'_>, def_id: DefId) -> bool {
    let tcx = cx.tcx;
    let name = tcx.item_name(def_id);
    if name.as_str() == "new_static" {
        return false;
    }
    if !matches!(name.as_str(), "from" | "new") {
        return false;
    }
    if let Some(impl_id) = tcx.impl_of_assoc(def_id) {
        let self_ty = tcx.type_of(impl_id).skip_binder();
        return is_shared_string(cx, self_ty);
    }
    if let Some(trait_id) = tcx.trait_of_assoc(def_id) {
        // The caller has already asserted that the call's result type is
        // `SharedString`, so a `From::from` call resolving here is
        // equivalent to `<SharedString as From<_>>::from`.
        let path = tcx.def_path_str(trait_id);
        return path == "core::convert::From" || path == "std::convert::From";
    }
    false
}

/// Match the canonical definition path of `gpui_shared_string::SharedString`.
/// Re-exports through `gpui` resolve back to the same `DefId`.
fn is_shared_string(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let did = adt.did();
    let krate = cx.tcx.crate_name(did.krate);
    if krate.as_str() != "gpui_shared_string" {
        return false;
    }
    cx.tcx.item_name(did).as_str() == "SharedString"
}

fn emit_shared_string(cx: &LateContext<'_>, call_span: Span, literal: LiteralSource) {
    let LiteralSource {
        contents,
        replace_span,
    } = literal;
    let byte_len = contents.len();

    // Use the original source text for the replacement where possible so we
    // preserve raw-string syntax, escapes, etc. Fall back to debug-formatting
    // the decoded contents if the source is unavailable (e.g. macro-generated).
    let replacement_lit = snippet_opt(cx, replace_span)
        .and_then(extract_embedded_string_literal)
        .unwrap_or_else(|| format!("{contents:?}"));

    let suggestion = format!("SharedString::new_static({replacement_lit})");

    span_lint_and_then(
        cx,
        SHARED_STRING_FROM_STR_LITERAL,
        call_span,
        "this `SharedString` construction heap-allocates on every call",
        |diag| {
            diag.note(format!(
                "the literal is {byte_len} bytes, which exceeds `SmolStr`'s {SMOL_STR_INLINE_CAP}-byte inline capacity, so `SmolStr::from` allocates an `Arc<str>` here",
            ));
            diag.note("`SharedString::new_static` stores the `'static` pointer directly and performs no allocation or copy");
            diag.span_suggestion(
                replace_span,
                "use the zero-cost static constructor",
                suggestion,
                Applicability::MachineApplicable,
            );
        },
    );
}

/// Given a snippet like `SharedString::from("hi")` or `"hi".into()`, extract
/// the first embedded string literal token (including any `r#"..."#` prefix)
/// so we can paste it back unchanged. This is a best-effort scanner and
/// returns `None` when the snippet has no literal or an unterminated one.
fn extract_embedded_string_literal(snippet: String) -> Option<String> {
    let bytes = snippet.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Raw string: optional `b`, then `r`, then `#`*, then `"`.
        let raw_start = i;
        let mut j = i;
        if j < bytes.len() && bytes[j] == b'b' {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'r' {
            let mut hashes = 0;
            let mut k = j + 1;
            while k < bytes.len() && bytes[k] == b'#' {
                hashes += 1;
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'"' {
                // Scan for closing `"` followed by the same number of `#`.
                let mut m = k + 1;
                while m < bytes.len() {
                    if bytes[m] == b'"' {
                        let mut close_hashes = 0;
                        let mut n = m + 1;
                        while close_hashes < hashes && n < bytes.len() && bytes[n] == b'#' {
                            close_hashes += 1;
                            n += 1;
                        }
                        if close_hashes == hashes {
                            return Some(snippet[raw_start..n].to_owned());
                        }
                    }
                    m += 1;
                }
                return None;
            }
        }
        // Regular string: optional `b`, then `"`, until matching unescaped `"`.
        let mut j = i;
        if j < bytes.len() && bytes[j] == b'b' {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'"' {
            let mut m = j + 1;
            while m < bytes.len() {
                match bytes[m] {
                    b'\\' => {
                        m += 2;
                        continue;
                    }
                    b'"' => return Some(snippet[raw_start..=m].to_owned()),
                    _ => m += 1,
                }
            }
            return None;
        }
        i += 1;
    }
    None
}

// ===========================================================================
// Lint B — ASYNC_BLOCK_WITHOUT_AWAIT
// ===========================================================================

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `async { … }` and `async move { … }` blocks whose body contains
    /// no `.await` expression at their own nesting level. Does not flag a block
    /// whose future is passed to a function or method call, stored in a struct
    /// literal field, or returned from a closure, because those positions
    /// require a future.
    ///
    /// ### Why is this bad?
    ///
    /// An async block without an `.await` wraps synchronous code in a `Future`
    /// state machine for no benefit. The state machine adds binary size, and
    /// the indirection may hide the fact that the code never actually yields.
    /// Either the `async` should be removed (the code is synchronous), or a
    /// missing `.await` is a bug.
    ///
    /// ### Example
    ///
    /// ```ignore
    /// let future = async { compute_something() };
    /// ```
    ///
    /// Use instead:
    ///
    /// ```ignore
    /// let value = compute_something();
    /// ```
    pub ASYNC_BLOCK_WITHOUT_AWAIT,
    Warn,
    "`async` block that contains no `.await` expression"
}

rustc_session::declare_lint_pass!(AsyncBlockWithoutAwait => [ASYNC_BLOCK_WITHOUT_AWAIT]);

fn is_await_desugar_call(cx: &LateContext<'_>, call_id: HirId) -> bool {
    matches!(
        cx.tcx.parent_hir_node(call_id),
        Node::Expr(Expr {
            kind: ExprKind::Match(scrutinee, _, MatchSource::AwaitDesugar),
            ..
        }) if scrutinee.hir_id == call_id
    )
}

fn future_is_required<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) -> bool {
    let mut child_id = expr.hir_id;
    for (parent_id, node) in cx.tcx.hir_parent_iter(expr.hir_id) {
        match node {
            Node::Block(block) => {
                if !block.expr.is_some_and(|tail| tail.hir_id == child_id) {
                    return false;
                }
            }
            Node::ExprField(_) => return true,
            Node::Arm(arm) => {
                if arm.body.hir_id != child_id {
                    return false;
                }
            }
            Node::Expr(parent) => match &parent.kind {
                ExprKind::Block(..)
                | ExprKind::DropTemps(..)
                | ExprKind::Use(..)
                | ExprKind::AddrOf(..) => {}
                ExprKind::If(cond, ..) => {
                    if cond.hir_id == child_id {
                        return false;
                    }
                }
                ExprKind::Match(scrutinee, ..) => {
                    if scrutinee.hir_id == child_id {
                        return false;
                    }
                }
                ExprKind::Closure(closure) => {
                    return matches!(closure.kind, ClosureKind::Closure)
                        && cx.tcx.hir_body(closure.body).value.hir_id == child_id;
                }
                ExprKind::Call(_, args) => {
                    if args.iter().any(|arg| arg.hir_id == child_id) {
                        return !is_await_desugar_call(cx, parent_id);
                    }
                    return false;
                }
                ExprKind::MethodCall(_, receiver, args, _) => {
                    if args.iter().any(|arg| arg.hir_id == child_id) {
                        return true;
                    }
                    if receiver.hir_id != child_id {
                        return false;
                    }
                }
                _ => return false,
            },
            _ => return false,
        }
        child_id = parent_id;
    }
    false
}

impl<'tcx> LateLintPass<'tcx> for AsyncBlockWithoutAwait {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }

        // Match only async blocks — not async function bodies or async closures.
        let ExprKind::Closure(Closure {
            kind:
                ClosureKind::Coroutine(CoroutineKind::Desugared(
                    CoroutineDesugaring::Async,
                    CoroutineSource::Block,
                )),
            body,
            ..
        }) = &expr.kind
        else {
            return;
        };

        // Trait methods are constrained by the trait's signature. If the trait
        // requires a method that returns a future, the implementor must produce
        // an async block even when their implementation has nothing to await.
        // The same holds for default bodies in the trait itself, which
        // `#[async_trait]` expands into an `async move` block on the user's span.
        let enclosing_body_owner = cx.tcx.hir_enclosing_body_owner(expr.hir_id);
        if is_def_id_trait_method(cx, enclosing_body_owner)
            || cx.tcx.def_kind(cx.tcx.local_parent(enclosing_body_owner)) == DefKind::Trait
        {
            return;
        }

        let body = cx.tcx.hir_body(*body);
        let mut visitor = AwaitVisitor {
            cx,
            found_await: false,
            async_depth: 0,
        };
        walk_expr(&mut visitor, body.value);

        if !visitor.found_await && !future_is_required(cx, expr) {
            span_lint_and_help(
                cx,
                ASYNC_BLOCK_WITHOUT_AWAIT,
                expr.span,
                "this `async` block contains no `.await`",
                None,
                "consider removing the `async` block or adding the missing `.await`",
            );
        }
    }
}

/// Walks the body of an async block looking for `.await` expressions. Tracks
/// nesting depth so that an `.await` inside a *nested* async block is not
/// attributed to the *outer* block.
struct AwaitVisitor<'a, 'tcx> {
    cx: &'a LateContext<'tcx>,
    found_await: bool,
    async_depth: usize,
}

impl<'tcx> Visitor<'tcx> for AwaitVisitor<'_, 'tcx> {
    type NestedFilter = nested_filter::OnlyBodies;

    fn maybe_tcx(&mut self) -> Self::MaybeTyCtxt {
        self.cx.tcx
    }

    fn visit_expr(&mut self, expr: &'tcx Expr<'tcx>) {
        if let ExprKind::Yield(_, YieldSource::Await { .. }) = expr.kind {
            if self.async_depth == 0 {
                self.found_await = true;
                return;
            }
        }

        let is_nested_async_block = matches!(
            expr.kind,
            ExprKind::Closure(Closure {
                kind: ClosureKind::Coroutine(CoroutineKind::Desugared(
                    CoroutineDesugaring::Async,
                    _
                )),
                ..
            })
        );

        if is_nested_async_block {
            self.async_depth += 1;
        }

        walk_expr(self, expr);

        if is_nested_async_block {
            self.async_depth -= 1;
        }
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    // cargo-nextest runs these two tests in parallel processes; both spawn
    // `cargo build` for the fixture/shared-string examples, and holding the
    // same target dir from two cargos waits on the build-directory lock until
    // the slow-timeout kills the test. A file lock in the target dir serializes
    // them across processes (a mutex cannot: nextest gives each its own).
    static UI_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn ui_test_guard() -> (std::sync::MutexGuard<'static, ()>, std::fs::File) {
        let lock = UI_TESTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-tests.lock");
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("failed to create UI test lock directory");
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .open(&path)
            .expect("failed to open UI test lock file");
        let mut locked = file;
        // flock(2) via libc would need a new dev-dependency; std exposes no
        // file lock, so poll with try_lock through /proc-free retry loop on
        // the OS lock acquired by `File::try_lock` (stable in std since 1.89).
        loop {
            match locked.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) => {
                    std::thread::sleep(std::time::Duration::from_millis(50))
                }
                Err(std::fs::TryLockError::Error(error)) => {
                    panic!("failed to lock UI test lock file: {error}")
                }
            }
        }
        (lock, locked)
    }

    use std::path::PathBuf;
    use std::process::Command;

    /// Build the test-fixture `gpui` crate and return rustc flags that make
    /// it available to standalone UI test files via `extern crate gpui`.
    fn gpui_fixture_rustc_flags() -> Vec<String> {
        let fixture_dir: PathBuf = [env!("CARGO_MANIFEST_DIR"), "test_fixture"]
            .iter()
            .collect();

        let status = Command::new("cargo")
            .args([
                "build",
                "--package",
                "gpui",
                "--package",
                "scheduler",
                "--package",
                "smol",
            ])
            .current_dir(&fixture_dir)
            .status()
            .expect("failed to run cargo build for gpui fixture");
        assert!(status.success(), "gpui fixture build failed");

        let rlib: PathBuf = fixture_dir.join("target/debug/libgpui.rlib");
        let scheduler_rlib: PathBuf = fixture_dir.join("target/debug/libscheduler.rlib");
        let smol_rlib: PathBuf = fixture_dir.join("target/debug/libsmol.rlib");
        let deps: PathBuf = fixture_dir.join("target/debug/deps");

        vec![
            "--edition=2021".to_string(),
            format!("--extern=gpui={}", rlib.display()),
            format!("--extern=scheduler={}", scheduler_rlib.display()),
            format!("--extern=smol={}", smol_rlib.display()),
            format!("-Ldependency={}", deps.display()),
        ]
    }

    #[test]
    fn ui() {
        let (_guard, _file_guard) = ui_test_guard();
        let flags = gpui_fixture_rustc_flags();
        // The whole path becomes `$DIR` in the output. With only `ui`, these letters are replaced
        // everywhere, also in the name of a lint.
        let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/ui");
        dylint_testing::ui::Test::src_base(env!("CARGO_PKG_NAME"), tests)
            .rustc_flags(flags)
            .run();
    }

    #[test]
    fn ui_shared_string() {
        let (_guard, _file_guard) = ui_test_guard();
        dylint_testing::ui_test_examples(env!("CARGO_PKG_NAME"));
    }
}
