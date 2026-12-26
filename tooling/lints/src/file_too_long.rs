use clippy_utils::diagnostics::span_lint_hir;
use rustc_hir::{HirId, Mod};
use rustc_lint::{LateContext, LateLintPass, LintContext};
use rustc_middle::lint::LintLevelSource;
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

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Checks the attribute that lets a file be too long. Its reason has to say how long the file
    /// may be: `expect(file_too_long, reason = "at most 2300 lines")`. The file may not be longer,
    /// and the number may not be more than 100 above the real length.
    ///
    /// ### Why is this bad?
    ///
    /// Without a number, a file that is already too long could grow without anyone noticing.
    pub FILE_LONGER_THAN_EXPECTED,
    Forbid,
    "a file that is longer than its `expect(file_too_long)` allows"
}

pub(crate) struct FileTooLong;

rustc_session::impl_lint_pass!(FileTooLong => [FILE_TOO_LONG, FILE_LONGER_THAN_EXPECTED]);

const MAX_LINES: usize = 1000;
const MAX_TEST_LINES: usize = 1500;
const MAX_LINES_LEFT: usize = 100;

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
        if lines <= limit {
            // `unfulfilled_lint_expectations` would say it for `expect`, but not for `allow`.
            if let LintLevelSource::Node { span, .. } =
                cx.tcx.lint_level_at_node(FILE_TOO_LONG, id).src
                && file.contains(span.lo())
                && !cx
                    .tcx
                    .lint_level_at_node(FILE_TOO_LONG, id)
                    .level
                    .is_error()
            {
                let message = format!("this file has only {lines} lines: remove the attribute");
                span_lint_hir(cx, FILE_LONGER_THAN_EXPECTED, id, span, message);
            }
        } else {
            let advice = if is_test {
                "move the tests of one topic to a module in a file of its own"
            } else {
                "move one topic to a module in a file of its own, and its tests with it"
            };
            let message = format!("this file has {lines} lines, the limit is {limit}: {advice}");
            // Attributes also apply to the modules inside, but this one is about a single file.
            if let LintLevelSource::Node { span, .. } =
                cx.tcx.lint_level_at_node(FILE_TOO_LONG, id).src
                && !file.contains(span.lo())
            {
                span_lint_hir(
                    cx,
                    FILE_LONGER_THAN_EXPECTED,
                    id,
                    first_line(&file),
                    message,
                );
                return;
            }
            // Reported for the module, so that an attribute at the top of the file applies.
            span_lint_hir(cx, FILE_TOO_LONG, id, first_line(&file), message);
            check_expectation(cx, id, lines, advice);
        }
    }
}

fn check_expectation(cx: &LateContext<'_>, id: HirId, lines: usize, advice: &str) {
    let level = cx.tcx.lint_level_at_node(FILE_TOO_LONG, id);
    let LintLevelSource::Node { span, reason, .. } = level.src else {
        return;
    };
    if level.level.is_error() {
        return;
    }
    let allowed = reason.and_then(|reason| {
        let text = reason.as_str().strip_prefix("at most ")?;
        text.strip_suffix(" lines")?.parse::<usize>().ok()
    });
    let message = match allowed {
        None => format!("the reason has to be \"at most {lines} lines\""),
        Some(allowed) if lines > allowed => format!(
            "this file grew to {lines} lines and may only get shorter: {advice}, \
             and don't raise the number"
        ),
        Some(allowed) if allowed - lines > MAX_LINES_LEFT => {
            format!("this file got shorter: lower the number to {lines}")
        }
        Some(_) => return,
    };
    span_lint_hir(cx, FILE_LONGER_THAN_EXPECTED, id, span, message);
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
    let length = file
        .src
        .as_ref()
        .and_then(|text| text.lines().next())
        .map_or(0, str::len);
    Span::with_root_ctxt(start, start + BytePos(length as u32))
}
