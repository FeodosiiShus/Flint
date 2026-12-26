use clippy_utils::diagnostics::span_lint_hir;
use rustc_hir::{HirId, Mod};
use rustc_lint::{LateContext, LateLintPass, LintContext};
use rustc_span::{BytePos, FileName, SourceFile, Span};

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a source file with more than 1000 lines, or more than 1500 if it only has tests:
    /// it is in a `tests` or `benches` folder, or its name is `tests` or ends in `_tests`.
    ///
    /// ### Why is this bad?
    ///
    /// Long files hold several topics. They are hard to find something in, to review, and to
    /// change in two branches at once.
    pub FILE_TOO_LONG,
    Warn,
    "a source file with too many lines"
}

pub(crate) struct FileTooLong;

rustc_session::impl_lint_pass!(FileTooLong => [FILE_TOO_LONG]);

const MAX_LINES: usize = 1000;
const MAX_TEST_LINES: usize = 1500;

impl<'tcx> LateLintPass<'tcx> for FileTooLong {
    fn check_mod(&mut self, cx: &LateContext<'tcx>, module: &'tcx Mod<'tcx>, id: HirId) {
        let span = module.spans.inner_span;
        if span.from_expansion() {
            return;
        }
        let file = cx.sess().source_map().lookup_source_file(span.lo());
        if !id.is_owner() || !starts_file(cx, id, &file) {
            return;
        }
        let lines = file.count_lines();
        let is_test = is_test_file(&file);
        let limit = if is_test { MAX_TEST_LINES } else { MAX_LINES };
        if lines > limit {
            let advice = if is_test {
                "move the tests of one topic to a module in a file of its own"
            } else {
                "move one topic to a module in a file of its own, and its tests with it"
            };
            // Reported for the module, so that an attribute at the top of the file applies.
            span_lint_hir(
                cx,
                FILE_TOO_LONG,
                id,
                first_line(&file),
                format!("this file has {lines} lines, the limit is {limit}: {advice}"),
            );
        }
    }
}

/// An inline `mod tests { ... }` is in the same file as the module around it.
fn starts_file(cx: &LateContext<'_>, id: HirId, file: &SourceFile) -> bool {
    id == rustc_hir::CRATE_HIR_ID || {
        let item = cx.tcx.hir_span_with_body(id);
        !file.contains(item.lo())
    }
}

fn is_test_file(file: &SourceFile) -> bool {
    let FileName::Real(name) = &file.name else {
        return false;
    };
    let Some(path) = name.local_path() else {
        return false;
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    stem == "tests"
        || stem.ends_with("_tests")
        || path
            .parent()
            .into_iter()
            .flat_map(|folder| folder.components())
            .any(|part| part.as_os_str() == "tests" || part.as_os_str() == "benches")
}

fn first_line(file: &SourceFile) -> Span {
    let start = file.start_pos;
    let length = file.src.as_ref().and_then(|text| text.lines().next()).map_or(0, str::len);
    Span::with_root_ctxt(start, start + BytePos(length as u32))
}
