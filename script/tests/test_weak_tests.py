import tempfile
import unittest
from collections import Counter
from pathlib import Path

from script_loader import load_script

weak_tests = load_script("weak-tests")


def mutant(function, replacement, line=2, column=5, return_type="-> bool", genre="FnValue"):
    return {
        "genre": genre,
        "file": "src/a.rs",
        "function": {"function_name": function, "return_type": return_type},
        "span": {"start": {"line": line, "column": column}},
        "replacement": replacement,
    }


class SwitchTests(unittest.TestCase):
    def test_only_whole_functions_get_a_switch(self):
        switches = weak_tests.switches_for(
            [
                mutant("is_open", "true"),
                mutant("is_open", "false"),
                mutant("is_open", "third"),
                mutant("is_open", "==", genre="BinaryOperator"),
                mutant("View::fmt", "Ok(Default::default())", line=9),
                mutant("names", "empty()", line=12, return_type="-> impl Iterator<Item = u8>"),
            ]
        )
        self.assertEqual([switch.replacement for switch in switches], ["true", "false"])

    def test_the_switches_stand_before_the_body(self):
        text = "fn is_open() -> bool {\n    let a = 1; a == 1\n}\nfn other() { work() }\n"
        switches = weak_tests.switches_for(
            [mutant("is_open", "true"), mutant("other", "()", line=4, column=14)]
        )
        self.assertEqual(
            weak_tests.with_switches(text, switches),
            "fn is_open() -> bool {\n    \n"
            "if crate::__weak_tests::broken(0) { return true; }\n"
            "let a = 1; a == 1\n}\n"
            "fn other() { \nif crate::__weak_tests::broken(1) { return (); }\nwork() }\n",
        )

    def test_an_error_names_the_switches_on_its_lines(self):
        with tempfile.TemporaryDirectory() as directory:
            checkout = Path(directory)
            (checkout / "a.rs").write_text(
                "fn a() {\nif crate::__weak_tests::broken(7) { return 1; }\n}\n"
            )
            span = {"file_name": "a.rs", "line_start": 2, "line_end": 2}
            error = {"spans": [], "children": [{"spans": [span], "children": []}]}
            self.assertEqual(weak_tests.switches_in_errors([error], checkout), {7})

    def test_the_function_that_the_fewest_tests_call_is_tried_first(self):
        switches = {
            switch.id: switch
            for switch in weak_tests.switches_for(
                [
                    mutant("common", "true", line=1),
                    mutant("rare", "true", line=5),
                    mutant("rare", "false", line=5),
                    mutant("unreached", "true", line=8),
                ]
            )
        }
        counts = Counter({switches[0].place: 40, switches[1].place: 1})
        order = weak_tests.order_of_attempts({0, 1}, switches, counts, attempts=3)
        self.assertEqual([switch.id for switch in order], [1, 2, 0])


class VerdictTests(unittest.TestCase):
    def test_a_test_that_calls_only_a_few_functions_is_no_suspect(self):
        switches = weak_tests.switches_for(
            [mutant(f"step_{line}", value, line=line) for line in range(5) for value in ("0", "1")]
        )
        self.assertTrue(weak_tests.Verdict("a", switches, noticed=False).is_suspicious)
        self.assertFalse(weak_tests.Verdict("a", switches[:8], noticed=False).is_suspicious)
        self.assertFalse(weak_tests.Verdict("a", switches, noticed=True).is_suspicious)


class RepeatedTests(unittest.TestCase):
    def test_tests_that_differ_only_in_literals_are_one_group(self):
        copies = "".join(
            f'#[test]\nfn case_{index}() {{\n    assert_eq!(len("{"x" * index}"), {index});\n}}\n'
            for index in range(12)
        )
        other = "#[gpui::test]\nasync fn other(cx: &mut App) {\n    assert!(open(cx));\n}\n"
        self.assertEqual(
            weak_tests.repeated_tests({"a.rs": copies + other}), [("a.rs", "case_0", 12)]
        )


if __name__ == "__main__":
    unittest.main()
