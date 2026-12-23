---
tags: [gpui-bench]
max_turns: 40
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit]
---

When a language server sends tens of thousands of results at once, our list view freezes for a second or two and the spinner stops. Before I fix it I want a benchmark that shows it. Write a plan into bench-plan.md: where the benchmark goes, how it is set up, what it measures, and the exact command to run it. Don't write the benchmark itself, and you can't run anything here. The repository is in the current directory.
