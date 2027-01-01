---
name: ui-check
description: >-
  Use the real Flint on Ubuntu like a person: start it, see what it shows, click
  and type, take and compare pictures, and write UI tests with xa11y and pytest.
  Use after any change the user can see, for "check it in the app", "click
  through", "screenshot", "does the button work", for a UI bug that has to be
  reproduced, and for tests in `script/ui-tests`, even if the user only says "look at
  it".
---

# Check the interface in the running app

[xa11y](https://xa11y.dev) reads the accessibility tree of Flint, the one screen readers use, and sends real mouse and keyboard input. Elements are found by role and name. `script/ui-check` only starts Flint for it: on a screen in memory, with a home and a project of its own, an agent that is made up, and no network.

Don't use `FLINT_UI_SCRIPT` for this. It clicks at fixed positions, and stays only for the check of the finished Mac app and for recording frames and memory.

## Use the app

```sh
script/ui-check start                       # builds Flint; the first build takes about 12 minutes, so run it in the background
script/ui-check tree                        # roles and names of what is shown
script/ui-check screenshot --out before.png
script/ui-check click 'button[name="Search everywhere"]'
script/ui-check type forecast
script/ui-check wait list_item              # the results are there
script/ui-check screenshot --out search.png
script/ui-check key Escape
script/ui-check wait 'tab[name="Files"]' --gone
script/ui-check screenshot --out after.png
npx --yes odiff-bin@4.5.1 before.png after.png difference.png
script/ui-check stop
```

After every step, wait for what it should change before you read the tree or take a picture: input returns at once, and Flint draws a moment later.

Look at the pictures too. Decide each step by what the last one showed.

- `start --binary FILE` skips the build. `start --start-page yes` opens no project, `start PATH` another one. `start --settings '{"theme": "One Light"}'` changes settings, `start --scale 1.5` gives pictures the size of those in `crates/*/design`.
- `click` waits until the element holds still. It takes `--button right`, `--count 2` and `--held Meta`.
- Shortcuts are those of the Mac app, with Cmd as `Meta`: `key a --held Meta,Shift`. Flint shows Cmd as `Super` here.
- All other commands are those of xa11y. `script/ui-check guide` explains them and the selectors.
- If Flint ends, the next command says why. What it printed is in `target/ui-check/output.log`; after `stop` its log is beside it as `Flint.log`.

The agent in the Agents window is "Claude Code". What it does depends on a word in the message: `question`, `permission`, `slow`, `fail`, `edit`, `plan`, `steps`, `subagent`, `long`, `form`, `approval`, `crash`, `proposal`, `login`, `send`, `page` or `media`. With anything else it reads a file and answers.

If an element isn't in the tree or has no name, a screen reader can't find it either. Give it a role and a name in the app, with the words that are on the screen or in its tooltip. Click at a position (`click --at X,Y`) only to go on looking, never in a test.

## Write a test

Tests are ordinary pytest tests in `script/ui-tests`; `test_example.py` shows the pattern, `conftest.py` what a test can use.

```sh
script/ui-check test -k search              # builds Flint first
script/ui-check test --flint target/debug/flint
```

1. Name the test after what a person does and gets.
2. Act on an element (`app.click`, `app.type`, `app.press`), then wait for what has to appear (`app.see`, `app.see_no`, `app.find(...).wait_until(...)`). Never sleep.
3. Assert text, state and presence. Compare a picture (`looks_like`) only for how something looks, and only the part it is about.

`--image-snapshot-update` saves new pictures in `script/ui-tests/pictures`. Look at them before you commit them.

After a failure, `target/ui-tests/<test>` holds a picture of the window, its tree and the log. A picture that differs is saved as `.new.png` and `.diff.png` next to the expected one.

Don't repeat a test until it passes: find out what it didn't wait for.

No check runs these tests yet. `gh workflow run ui-check.yml --ref <branch>` runs them on GitHub's Ubuntu runners, three times on a cold build and three times on the saved build of `main` (about a quarter of the crates are compiled again), ten times each. The durations of the steps are the measurement, and a run with a failed test keeps pictures, trees and logs as an artifact.
