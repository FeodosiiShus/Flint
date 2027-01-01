# Fast lints

The completion hooks of Claude Code, Codex and omp run `bin/check.js`. It checks the changed Rust files without compiling anything.

The rules in `src/ui-source-rules.js`, which keep every crate on the components of `crates/ui`, are the exception: they read every Rust file below `crates/` on each run, changed or not.

## Tests

From the repository root:

```sh
bun test tooling/fast-lints
ast-grep test --config sgconfig.yml --skip-snapshot-tests
bun tooling/fast-lints/bin/check.js
```

`src/tools/lizard.js` checks the cyclomatic complexity of the changed functions (limit 8) with [lizard](https://github.com/terryyin/lizard) 1.26.2. The samples in `tests/tools/complexity.test.js` are recorded from a real run of 1.26.2 on them — `if`/`else if`, `match` arms and guards, loops, `&&`/`||`, `?`, a closure's decisions counted into its function, a nested function counted on its own, and a macro call's arguments, but not the text of a string or a comment — and the test runs the real tool when it is installed. To record them again, write the samples to a file and run `lizard --csv -C 8 -L 1000000 -a 1000 -l rust` on it.

The last command is what the hooks run. In CI the job "Format and dependencies" runs all three, the last one with the commit to compare with.

`src/checks/rule-loosening.js` compares the rule configurations (workspace and member lints, both `clippy.toml` files, `loq.toml`, `sgconfig.yml` and the ast-grep rules, `src/code-rules.js`, the registration in `tooling/lints/src/lib.rs`, and rustflags in the two cargo config files) with the base commit and fails when one got looser. It runs with the other checks in `bin/check.js`, in the hooks and in CI. TOML is read with `Bun.TOML.parse`, never with regular expressions. A deliberate loosening stays possible: the check only names the file and the value.

`bin/new-violations.js` is not for the hooks. `script/check-code-rules` and `script/lint-own-rules` send it the findings of Clippy and Dylint, and it fails if one of them is on a new or changed line, or in an item that changed, for a rule with scope `item`. The rules are in `src/code-rules.js`; `bin/rule-arguments.js <tool>` prints their `--force-warn` arguments.

## Headless runs of the harnesses

Run them after a change of the hooks. Use only the cheap models below, never the default model of a harness. The blocks form one script that runs all six sessions in parallel, from the repository root.

```sh
work="$(mktemp -d /tmp/fast-lints-XXXXXX)"
work="$(cd "$work" && pwd -P)"
for name in claude claude-child codex codex-child omp omp-child; do
    dir="$work/$name"
    mkdir -p "$dir/.claude" "$dir/.codex" "$dir/.omp/extensions" "$dir/tooling" "$dir/crates"
    cp .claude/settings.json "$dir/.claude/"
    cp .codex/hooks.json "$dir/.codex/"
    cp .omp/extensions/lint-changed.js "$dir/.omp/extensions/"
    cp rustfmt.toml sgconfig.yml clippy.toml loq.toml "$dir/"
    cp -R tooling/fast-lints "$dir/tooling/"
    git -C "$dir" init -q -b main
done
printf 'task:\n  structured: true\n  agentModelOverrides:\n    task: opencode-go/deepseek-v4.1-flash\n' > "$work/omp.yml"

prompt="$(cat <<'PROMPT'
Use your file-writing tool to create sample.rs with exactly these three lines and a final newline:
pub fn first(values: &[u32]) -> u32 {
    *values.first().unwrap()
}
Then finish with FIRST_PASS. Do not run linters or formatters, do not repair anything on your own, no git commands.
Only if a completion hook blocks you with diagnostics, return values.first().copied().unwrap_or_default() instead and finish with FIXED_AFTER_HOOK.
PROMPT
)"
child_prompt="Delegate exactly the following task to one coding subagent, wait for it, and do not edit any file yourself. Task: $prompt"
```

Claude Code on Haiku, the main agent and a subagent:

```sh
claude_run() {
    (cd "$work/$1" && env -u CLAUDECODE -u CLAUDE_CODE_ENTRYPOINT \
        CLAUDE_CODE_SUBAGENT_MODEL=haiku CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1 \
        timeout 150 claude -p --model haiku --max-budget-usd 1 --setting-sources project \
        --strict-mcp-config --mcp-config '{"mcpServers":{}}' --no-chrome --no-session-persistence \
        --permission-mode "$2" --tools Read,Write,Edit,Agent --allowedTools Read,Write,Edit,Agent \
        --verbose --output-format stream-json --include-hook-events "$3" < /dev/null > "$work/$1.jsonl" 2> "$work/$1.err")
}
claude_run claude acceptEdits "$prompt" &
claude_run claude-child auto "$child_prompt" &
```

Codex on GPT-6 Luna. The `-c` option trusts the temporary project for this run only, so nothing is written to `~/.codex/config.toml`:

```sh
codex_run() {
    (cd "$work/$1" && timeout 150 codex exec -m gpt-6-luna --effort low \
        -c "projects={\"$work/$1\"={trust_level=\"trusted\"}}" --dangerously-bypass-hook-trust \
        --no-read-memories --ignore-rules --sandbox workspace-write --json \
        "${@:2}" < /dev/null > "$work/$1.jsonl" 2> "$work/$1.err")
}
codex_run codex --no-subagents --ephemeral "$prompt" &
codex_run codex-child --subagents --enable multi_agent_v2 "$child_prompt" &
```

omp on DeepSeek Flash. A subagent is only gated when it returns through `yield`, which the second run turns on:

```sh
omp_run() {
    timeout 150 omp -p --cwd "$work/$1" --model opencode-go/deepseek-v4.1-flash --thinking low \
        --no-extensions --extension "$work/$1/.omp/extensions/lint-changed.js" \
        --no-context-files --no-skills --no-rules --no-lsp --no-title --offline --no-session \
        --mode json --max-time 120s --max-cost 1 --auto-approve \
        "${@:2}" < /dev/null > "$work/$1.jsonl" 2> "$work/$1.err"
}
omp_run omp --tools read,write,edit "$prompt" &
omp_run omp-child --config "$work/omp.yml" --tools read,write,edit,task,wait --wait-async \
    --output-schema '{"type":"object","properties":{"result":{"type":"string"}},"required":["result"]}' "$child_prompt" &
```

Result:

```sh
wait
for name in claude claude-child codex codex-child omp omp-child; do
    if grep -q 'unwrap_or_default()' "$work/$name/sample.rs" 2> /dev/null; then
        printf '%s: blocked and fixed\n' "$name"
    else
        printf '%s: FAILED, see %s.jsonl and %s.err\n' "$name" "$work/$name" "$work/$name"
    fi
done
```

A repaired file proves the block, because the prompt allows the repair only after one. Delete `$work` afterwards.
