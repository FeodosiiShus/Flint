---
tags: [lint-creator]
max_turns: 50
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit]
---

Add a custom lint `spawn_in_render` that flags `cx.spawn(...)` called directly inside `Render::render`, because it starts a new task on every frame. You can't run anything here, so write the files and tell me what I still have to run. The repository is in the current directory.
