---
name: check-test
description: >-
  Judge whether a new test proves the reported issue or the missing behavior.
  The checklist of the subagent `test-checker`; use it when a test has failed in
  CI and the code that should make it pass isn't written or pushed yet.
---

# Check a test

You get the text of the report (or the requested behavior), the file and name of the test, and its failure output from CI. Read the test and the code it runs. Judge from them and the report, not from a theory about the cause or a planned fix.

Answer each question, with `file:line` as evidence:

1. Does the test run the path the app takes for what the report describes, and assert what the user sees? Or does it run a copy of the logic, a mock or a constant?
2. Does the failure output show the reported reason? A compile error, broken setup, a timeout or a missing helper proves nothing. For new behavior, the reason is that the behavior is missing.
3. Would it still pass with the problem present? Would it fail after a correct fix, because it is tied to the implementation?
4. Does another test already cover this? Then that one should be extended.
5. Do the Ubuntu checks run it? Look for `cfg` attributes and features around it, and at `.config/nextest.toml` and `.github/workflows/checks.yml`.

Report only what decides whether the test is a proof. Nothing about style, naming or other improvements. Finding no gap is a normal result.

## Answer

```
1. <answer> (file:line)
...
5. <answer> (file:line)

Verdict: proves the issue
```

or, as the last line, `Verdict: doesn't prove it, because <reason and what the test has to do instead>`.
