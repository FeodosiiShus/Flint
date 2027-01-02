import { expect, test } from "bun:test";
import { rmSync } from "node:fs";
import { join } from "node:path";
import { checkRepository } from "../../src/pipeline.js";
import { createRepo } from "../support/repo.js";

const ROOT_CARGO = `[workspace]
members = ["crates/example"]

[workspace.lints.rust]
unsafe_code = "allow"

[workspace.lints.clippy]
unwrap_used = "deny"
dbg_macro = "deny"
style = { level = "allow", priority = -1 }
`;

const MEMBER_CARGO = `[package]
name = "example"
version = "0.1.0"

[lints]
workspace = true
`;

const LOQ = `default_max_lines = 1000000000

[[rules]]
path = "**/*.rs"
max_lines = 1000

[[rules]]
path = "crates/example/src/big.rs"
max_lines = 5000
`;

const CLIPPY = `excessive-nesting-threshold = 10
too-many-lines-threshold = 150
cognitive-complexity-threshold = 8
allow-unwrap-in-tests = true
disallowed-methods = [
    { path = "std::process::Command::spawn" },
]
disallowed-types = [
    { path = "std::collections::HashMap" },
]
`;

function baseFiles() {
  return {
    "Cargo.toml": ROOT_CARGO,
    "crates/example/Cargo.toml": MEMBER_CARGO,
    "crates/example/src/lib.rs": "pub fn ok() {}\n",
    "crates/example/src/big.rs": "pub fn big() {}\n",
    "loq.toml": LOQ,
    "clippy.toml": CLIPPY,
    "crates/git/clippy.toml": CLIPPY,
    "sgconfig.yml": "ruleDirs:\n  - tooling/fast-lints/ast-grep/rules\n",
    ".cargo/config.toml": '[target.x86_64-unknown-linux-gnu]\nrustflags = ["-C", "link-arg=-fuse-ld=mold"]\n',
    ".github/actions/setup-rust/cargo-config.toml": '[target.x86_64-unknown-linux-gnu]\nrustflags = ["-C", "link-arg=-fuse-ld=mold"]\n',
    "tooling/lints/src/lib.rs": 'pub fn register_lints() {\n    lint_store.register_lints(&[\n        DISGUISED_INDEXING,\n        TOO_MANY_FIELDS,\n    ]);\n    lint_store.register_late_pass(|_| Box::new(disguised_indexing::DisguisedIndexing));\n    lint_store.register_late_pass(|_| Box::new(too_many_fields::TooManyFields));\n}\n',
  };
}

async function setup(extra) {
  const repo = createRepo();
  for (const [file, content] of Object.entries(baseFiles())) {
    repo.write(file, content);
  }
  if (extra) {
    for (const [file, content] of Object.entries(extra)) {
      repo.write(file, content);
    }
  }
  repo.commit();
  return repo;
}

async function problemsFor(repo) {
  const { problems, errors } = await checkRepository(repo.root);
  return [...problems, ...errors];
}

async function expectLoosened(setupFiles, changedFiles, needle) {
  const repo = await setup(setupFiles);
  try {
    for (const [file, content] of Object.entries(changedFiles)) {
      repo.write(file, content);
    }
    const text = (await problemsFor(repo)).join("\n");
    expect(text).toContain(needle);
  } finally {
    repo.remove();
  }
}

async function expectPasses(setupFiles, changedFiles) {
  const repo = await setup(setupFiles);
  try {
    for (const [file, content] of Object.entries(changedFiles)) {
      repo.write(file, content);
    }
    const all = await problemsFor(repo);
    expect(all.filter((line) => line.includes("rule_loosening"))).toEqual([]);
  } finally {
    repo.remove();
  }
}

test("workspace lint removal, lowering, and new allow fail; raising and new deny pass", async () => {
  await expectLoosened({}, { "Cargo.toml": ROOT_CARGO.replace('dbg_macro = "deny"\n', "") }, "Cargo.toml: rule_loosening: workspace lint clippy.dbg_macro");
  await expectLoosened({}, { "Cargo.toml": ROOT_CARGO.replace('unwrap_used = "deny"', 'unwrap_used = "warn"') }, "unwrap_used level lowered: deny -> warn");
  await expectLoosened({}, { "Cargo.toml": `${ROOT_CARGO}panic = "allow"\n` }, "new workspace lint clippy.panic at level allow");
  await expectPasses({}, { "Cargo.toml": ROOT_CARGO.replace('unwrap_used = "deny"', 'unwrap_used = "forbid"').replace('unsafe_code = "allow"', 'unsafe_code = "warn"').replace('style = { level = "allow", priority = -1 }', 'style = { level = "allow", priority = -1 }\npanic = "deny"') });
  await expectLoosened({}, { "Cargo.toml": ROOT_CARGO.replace("priority = -1", "priority = 100") }, "style priority raised: -1 -> 100 at level allow");
  await expectPasses({}, { "Cargo.toml": ROOT_CARGO.replace("priority = -1", "priority = -5") });
});

test("member missing lints.workspace fails; keeping it passes", async () => {
  await expectLoosened({}, { "crates/example/Cargo.toml": MEMBER_CARGO.replace("workspace = true\n", "") }, "crates/example/Cargo.toml: rule_loosening: lints.workspace = true is missing");
  await expectLoosened({}, { "crates/example/Cargo.toml": `${MEMBER_CARGO}unwrap_used = "allow"\n` }, "has its own [lints] table (unwrap_used)");
  await expectPasses({}, { "crates/example/Cargo.toml": MEMBER_CARGO });
});

test("clippy threshold raised and allow-in-tests added fail; lower passes", async () => {
  for (const file of ["clippy.toml", "crates/git/clippy.toml"]) {
    await expectLoosened({}, { [file]: CLIPPY.replace("too-many-lines-threshold = 150", "too-many-lines-threshold = 151") }, `${file}: rule_loosening: too-many-lines-threshold threshold raised: 150 -> 151`);
    await expectLoosened({}, { [file]: CLIPPY.replace("allow-unwrap-in-tests = true", "allow-unwrap-in-tests = true\nallow-panic-in-tests = true") }, "allow-panic-in-tests was added");
    await expectLoosened({}, { [file]: CLIPPY.replace('    { path = "std::process::Command::spawn" },\n', "") }, "disallowed-methods entry removed: std::process::Command::spawn");
    await expectLoosened({}, { [file]: CLIPPY.replace('    { path = "std::collections::HashMap" },\n', "") }, "disallowed-types entry removed: std::collections::HashMap");
    await expectPasses({}, { [file]: CLIPPY.replace("too-many-lines-threshold = 150", "too-many-lines-threshold = 149").replace("{ path = \"std::process::Command::spawn\" }", "{ path = \"std::process::Command::spawn\" },\n    { path = \"std::process::Command::output\" }") });
    await expectLoosened({}, { [file]: CLIPPY.replace("excessive-nesting-threshold = 10\n", "") }, "excessive-nesting-threshold threshold raised: 10 -> 0");
    await expectLoosened({}, { [file]: CLIPPY.replace("excessive-nesting-threshold = 10", "excessive-nesting-threshold = 0") }, "excessive-nesting-threshold threshold raised: 10 -> 0");
    await expectPasses({}, { [file]: CLIPPY.replace("too-many-lines-threshold = 150\n", "") });
    await expectLoosened({}, { [file]: CLIPPY.replace("cognitive-complexity-threshold = 8\n", "") }, `${file}: rule_loosening: cognitive-complexity-threshold threshold raised: 8 -> 25`);
    await expectLoosened({ [file]: "cognitive-complexity-threshold = 15\n" }, { [file]: "cognitive-complexity-threshold = 16\n" }, "cognitive-complexity-threshold threshold raised: 15 -> 16");
    await expectPasses({ [file]: "cognitive-complexity-threshold = 15\n" }, { [file]: "cognitive-complexity-threshold = 14\n" });
  }
});

test("loq number raised or new path rule fails; lower and removal of a specific rule pass", async () => {
  await expectLoosened({}, { "loq.toml": LOQ.replace("\nmax_lines = 1000", "\nmax_lines = 1001") }, "max_lines for **/*.rs raised: 1000 -> 1001");
  await expectLoosened({}, { "loq.toml": LOQ.replace("default_max_lines = 1000000000", "default_max_lines = 2000000000") }, "default_max_lines raised");
  await expectLoosened({}, { "loq.toml": `${LOQ}\n[[rules]]\npath = "crates/example/src/new.rs"\nmax_lines = 9999\n` }, "rule for a path was added: crates/example/src/new.rs");
  await expectPasses({}, { "loq.toml": LOQ.replace("\nmax_lines = 1000", "\nmax_lines = 900").replace("max_lines = 5000", "max_lines = 4000") });
  await expectPasses({}, { "loq.toml": LOQ.replace('\n[[rules]]\npath = "crates/example/src/big.rs"\nmax_lines = 5000\n', "") });
});

test("loq rename takes its rule along, raised does not", async () => {
  const repo = await setup({
    "crates/example/src/big.rs": "pub fn big() {}\n",
  });
  try {
    repo.git("mv", "crates/example/src/big.rs", "crates/example/src/large.rs");
    repo.write("loq.toml", LOQ.replace("crates/example/src/big.rs", "crates/example/src/large.rs"));
    expect((await problemsFor(repo)).filter((line) => line.includes("rule_loosening"))).toEqual([]);
    repo.write("loq.toml", LOQ.replace("crates/example/src/big.rs", "crates/example/src/large.rs").replace("max_lines = 5000", "max_lines = 5001"));
    expect((await problemsFor(repo)).join("\n")).toContain("renamed crates/example/src/big.rs -> crates/example/src/large.rs raised");
  } finally {
    repo.remove();
  }
});

test("loq rename edited in the same change takes its rule along", async () => {
  const many = Array.from({ length: 20 }, (_, i) => `pub fn f${i}() {}\n`).join("");
  const repo = await setup({ "crates/example/src/big.rs": many });
  try {
    // A plain unstaged rename: git pairs no R entry, so the credit must come from kept lines.
    repo.git("rm", "-q", "--cached", "crates/example/src/big.rs");
    rmSync(join(repo.root, "crates/example/src/big.rs"));
    repo.write("crates/example/src/large.rs", `${many}pub fn extra() {}\n`);
    repo.write("loq.toml", LOQ.replace("crates/example/src/big.rs", "crates/example/src/large.rs"));
    expect((await problemsFor(repo)).filter((line) => line.includes("rule_loosening"))).toEqual([]);
    // A file that keeps almost nothing of the deleted one is not its rename.
    repo.write("crates/example/src/large.rs", "pub fn unrelated() {}\n");
    expect((await problemsFor(repo)).join("\n")).toContain("rule for a path was added: crates/example/src/large.rs");
  } finally {
    repo.remove();
  }
});

test("sgconfig and ast-grep rule removal fail; adding a rule passes", async () => {
  await expectLoosened({}, { "sgconfig.yml": "ruleDirs: []\n" }, "rule directory removed");
  await expectPasses({}, { "sgconfig.yml": "ruleDirs:\n  - tooling/fast-lints/ast-grep/rules\n  - tooling/other-rules\n" });
  const repo = await setup({});
  try {
    rmSync(join(repo.root, "tooling/fast-lints/ast-grep/rules/no-dbg-macro.yml"));
    expect((await problemsFor(repo)).join("\n")).toContain("ast-grep rule removed: no-dbg-macro");
  } finally {
    repo.remove();
  }
  const repo2 = await setup({});
  try {
    repo2.write("tooling/fast-lints/ast-grep/rules/no-new-thing.yml", "id: no-new-thing\nlanguage: Rust\n");
    expect((await problemsFor(repo2)).filter((line) => line.includes("rule_loosening"))).toEqual([]);
  } finally {
    repo2.remove();
  }
});

test("code-rules removal, item to line, and tests true to false fail; stricter passes", async () => {
  const file = "tooling/fast-lints/src/code-rules.js";
  await expectLoosened({}, { [file]: "export const CODE_RULES = [];\n" }, "rule removed: unwrap_used");
  const repo = await setup({});
  try {
    const text = await Bun.file(join(repo.root, file)).text();
    repo.write(file, text.replace('"item"', '"line"'));
    expect((await problemsFor(repo)).join("\n")).toContain("scope loosened: item -> line");
    repo.write(file, text.replace("tests: true", "tests: false"));
    expect((await problemsFor(repo)).join("\n")).toContain("tests: true -> false");
    repo.write(file, text.replace('    scope: "item",\n', ""));
    expect((await problemsFor(repo)).join("\n")).toContain("scope loosened: item -> line (missing)");
    repo.write(file, text.replace("    tests: true,\n", ""));
    expect((await problemsFor(repo)).join("\n")).toContain("tests: true -> false (missing)");
    repo.write(file, text.replace('scope: "line"', 'scope: "item"').replace("tests: false", "tests: true"));
    expect((await problemsFor(repo)).filter((line) => line.includes("rule_loosening"))).toEqual([]);
  } finally {
    repo.remove();
  }
});

test("dylint lint deregistration fails; registering a new one passes", async () => {
  const file = "tooling/lints/src/lib.rs";
  const repo = await setup({});
  try {
    const text = await Bun.file(join(repo.root, file)).text();
    repo.write(file, text.replace("        DISGUISED_INDEXING,\n", ""));
    expect((await problemsFor(repo)).join("\n")).toContain("lint is no longer registered: DISGUISED_INDEXING");
    repo.write(file, text.replace("    lint_store.register_late_pass(|_| Box::new(disguised_indexing::DisguisedIndexing));\n", ""));
    expect((await problemsFor(repo)).join("\n")).toContain("lint is no longer registered: disguised_indexing::DisguisedIndexing");
    repo.write(file, text.replace("        TOO_MANY_FIELDS,\n", "        TOO_MANY_FIELDS,\n        BRAND_NEW_LINT,\n"));
    expect((await problemsFor(repo)).filter((line) => line.includes("rule_loosening"))).toEqual([]);
  } finally {
    repo.remove();
  }
});

test("cap-lints and allow rustflags fail; other rustflags pass", async () => {
  for (const file of [".cargo/config.toml", ".github/actions/setup-rust/cargo-config.toml"]) {
    await expectLoosened({}, { [file]: '[build]\nrustflags = ["--cap-lints", "warn"]\n' }, "forbidden rustflag added: --cap-lints");
    await expectLoosened({}, { [file]: '[build]\nrustflags = ["-Awarnings"]\n' }, "forbidden rustflag added: -Awarnings");
    await expectLoosened({}, { [file]: '[build]\nrustflags = ["--allow", "warnings"]\n' }, "forbidden rustflag added: --allow");
    await expectPasses({}, { [file]: '[build]\nrustflags = ["-D", "warnings", "-C", "opt-level=2"]\n' });
  }
});

test("a file that cannot be parsed fails", async () => {
  await expectLoosened({}, { "Cargo.toml": "[workspace.lints.clippy\n" }, "Cargo.toml: rule_loosening: cannot be parsed");
  await expectLoosened({}, { "loq.toml": "default_max_lines = [\n" }, "loq.toml: rule_loosening: cannot be parsed");
  // A new committed allow rustflag in an unparseable file also fails (parse error is reported).
  await expectLoosened({}, { ".cargo/config.toml": "[build\n" }, ".cargo/config.toml: rule_loosening: cannot be parsed");
});
