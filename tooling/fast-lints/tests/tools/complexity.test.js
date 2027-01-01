import { expect, test } from "bun:test";
import { chmodSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { checkComplexity, LIMIT, parseComplexityReport } from "../../src/tools/lizard.js";
import { checkRepository } from "../../src/pipeline.js";
import { createRepo } from "../support/repo.js";
import { withOnlyGit } from "../support/environment.js";

// A helper script that stands in for lizard, so the counts below are the ones that lizard 1.26.2
// gives for these samples and the tests don't need the tool itself.
function fakeLizard(repo, bins = "bin") {
  const directory = join(repo.root, bins);
  mkdirSync(directory, { recursive: true });
  const script = join(directory, "lizard");
  writeFileSync(
    script,
    `#!/usr/bin/env bun
const args = process.argv.slice(2);
const files = [];
for (let index = 0; index < args.length; index += 1) {
  if (args[index] === "-l" || args[index] === "-C" || args[index] === "-L" || args[index] === "-a") {
    index += 1;
  } else if (!args[index].startsWith("-")) {
    files.push(args[index]);
  }
}
for (const file of files) {
  console.log('9,9,1,1,1,"x@1-1@' + file + '","' + file + '","complex","x",1,1');
}
`,
  );
  chmodSync(script, 0o755);
  return directory;
}

const counts = `
pub fn plain(x: u32) -> u32 { x }
pub fn if_chain(x: u32) -> u32 {
    if x == 1 { 1 } else if x == 2 { 2 } else if x == 3 { 3 } else { 4 }
}
pub fn match_arms(x: u32) -> u32 {
    match x { 1 => 1, 2 => 2, 3 => 3, 4 => 4, _ => 5 }
}
pub fn while_let(mut it: impl Iterator<Item = u32>) -> u32 {
    let mut s = 0;
    while let Some(v) = it.next() { s += v; }
    s
}
pub fn and_or(x: u32, y: u32) -> bool { x > 1 && y > 1 && y < 10 || x == 0 }
pub fn early(v: Option<u32>) -> Option<u32> { let a = v?; Some(a + 1) }
pub fn two_early(a: Option<u32>, b: Option<u32>) -> Option<u32> { let a = a?; let b = b?; Some(a + b) }
pub fn closure_user(x: u32) -> u32 {
    let f = |v| if v > 1 { v } else { 0 };
    f(x) + f(x + 1)
}
pub fn closure_only(x: u32) -> u32 {
    let f = |v| { if v == 1 { 1 } else if v == 2 { 2 } else if v == 3 { 3 } else if v == 4 { 4 } else if v == 5 { 5 } else if v == 6 { 6 } else if v == 7 { 7 } else if v == 8 { 8 } else { 9 } };
    f(x)
}
pub fn outer(x: u32) -> u32 {
    fn inner(v: u32) -> u32 { if v > 1 { v } else { 0 } }
    inner(x)
}
pub fn macro_user(x: u32) -> u32 {
    let v = vec![1, 2, 3];
    v.len() as u32 + x
}
pub fn for_loop(xs: &[u32]) -> u32 {
    let mut s = 0;
    for v in xs { if *v > 0 { s += *v; } }
    s
}
pub fn guard_match(x: u32) -> u32 {
    match x { v if v > 1 => 1, v if v > 2 => 2, _ => 3 }
}
pub fn in_string() -> &'static str { "if x && y || z ?" }
pub fn in_comment(x: u32) -> u32 { // if if if && ||
    x }
pub struct S;
impl S {
    pub fn method(&self, x: u32) -> u32 { if x > 1 { x } else { 0 } }
}
`;

// The output of lizard 1.26.2 (`lizard --csv -C 8 -L 1000000 -a 1000 -l rust counts.rs`) on the
// samples in `counts` above, which start on line 2 there; the file name is the one below.
const recorded = `1,1,12,1,1,"plain@1-1@src/lib.rs","src/lib.rs","plain","plain x : u32",1,1
3,4,38,1,3,"if_chain@2-4@src/lib.rs","src/lib.rs","if_chain","if_chain x : u32",2,4
3,5,34,1,3,"match_arms@5-7@src/lib.rs","src/lib.rs","match_arms","match_arms x : u32",5,7
5,2,43,1,5,"while_let@8-12@src/lib.rs","src/lib.rs","while_let","while_let mut it : impl Iterator < Item = u32 >",8,12
1,4,30,2,1,"and_or@13-13@src/lib.rs","src/lib.rs","and_or","and_or x : u32 , y : u32",13,13
1,2,29,1,1,"early@14-14@src/lib.rs","src/lib.rs","early","early v : Option < u32 >",14,14
1,3,42,2,1,"two_early@15-15@src/lib.rs","src/lib.rs","two_early","two_early a : Option < u32 > , b : Option < u32 >",15,15
4,2,40,1,4,"closure_user@16-19@src/lib.rs","src/lib.rs","closure_user","closure_user x : u32",16,19
4,9,91,1,4,"closure_only@20-23@src/lib.rs","src/lib.rs","closure_only","closure_only x : u32",20,23
1,2,22,1,1,"inner@25-25@src/lib.rs","src/lib.rs","inner","inner v : u32",25,25
4,1,16,1,4,"outer@24-27@src/lib.rs","src/lib.rs","outer","outer x : u32",24,27
4,1,33,1,4,"macro_user@28-31@src/lib.rs","src/lib.rs","macro_user","macro_user x : u32",28,31
5,3,39,1,5,"for_loop@32-36@src/lib.rs","src/lib.rs","for_loop","for_loop xs : & [ u32 ]",32,36
3,5,34,1,3,"guard_match@37-39@src/lib.rs","src/lib.rs","guard_match","guard_match x : u32",37,39
1,1,11,0,1,"in_string@40-40@src/lib.rs","src/lib.rs","in_string","in_string",40,40
2,1,12,1,2,"in_comment@41-42@src/lib.rs","src/lib.rs","in_comment","in_comment x : u32",41,42
1,2,25,2,1,"method@45-45@src/lib.rs","src/lib.rs","method","method & self , x : u32",45,45
`;

test("the samples are counted the way the limit expects", () => {
  expect(LIMIT).toBe(8);
  expect(parseComplexityReport(recorded).map((fn) => [fn.name, fn.complexity])).toEqual([
    ["plain", 1],
    ["if_chain", 4],
    ["match_arms", 5],
    ["while_let", 2],
    ["and_or", 4],
    ["early", 2],
    ["two_early", 3],
    ["closure_user", 2],
    ["closure_only", 9],
    ["inner", 2],
    ["outer", 1],
    ["macro_user", 1],
    ["for_loop", 3],
    ["guard_match", 5],
    ["in_string", 1],
    ["in_comment", 1],
    ["method", 2],
  ]);
});

test.skipIf(!Bun.which("lizard"))("the samples go through the real lizard when it is installed", async () => {
  const repo = createRepo();
  try {
    repo.write("src/lib.rs", counts);
    const problems = await checkComplexity(repo.root, ["src/lib.rs"], async () => true);
    expect(problems).toEqual([
      "src/lib.rs:21: cyclomatic_complexity: closure_only has a cyclomatic complexity of 9/8; split it so each part is easier to follow",
    ]);
  } finally {
    repo.remove();
  }
});

test("a function above the limit is reported only when one of its lines changed", async () => {
  const repo = createRepo();
  const previous = process.env.PATH;
  try {
    const directory = fakeLizard(repo);
    process.env.PATH = `${directory}:${previous}`;
    repo.write("crates/lib.rs", "fn complex() {}\nfn simple() {}\n");
    repo.commit();
    repo.write("crates/lib.rs", "fn complex() {}\nfn simple() {}\n\nfn other() {}\n");
    let result = await checkComplexity(repo.root, ["crates/lib.rs"], async () => false);
    expect(result).toEqual([]);
    result = await checkComplexity(
      repo.root,
      ["crates/lib.rs"],
      async ({ line, endLine }) => line <= 1 && endLine >= 1,
    );
    expect(result).toEqual([
      "crates/lib.rs:1: cyclomatic_complexity: complex has a cyclomatic complexity of 9/8; split it so each part is easier to follow",
    ]);
    const untouched = await checkRepository(repo.root);
    expect(untouched.problems.filter((problem) => problem.includes("cyclomatic_complexity"))).toEqual(
      [],
    );
    // The function's own line changed, so it is reported.
    repo.write("crates/lib.rs", "fn complex() -> u32 { 1 }\nfn simple() {}\n\nfn other() {}\n");
    const changed = await checkRepository(repo.root);
    expect(changed.problems.some((problem) => problem.includes("cyclomatic_complexity"))).toBe(true);
  } finally {
    process.env.PATH = previous;
    repo.remove();
  }
});

test("without lizard the check is skipped with a note", async () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", counts);
    let message = "";
    const previous = process.env.PATH;
    try {
      // No lizard in the only-git environment, whatever the machine has.
      await withOnlyGit(async (env) => {
        process.env.PATH = env.PATH;
        try {
          await checkComplexity(repo.root, ["crates/lib.rs"], async () => true);
        } catch (error) {
          message = error.message;
        }
      });
    } finally {
      process.env.PATH = previous;
    }
    expect(message).toContain("lizard is not installed");
    expect(message).toContain("pipx install lizard==1.26.2");
  } finally {
    repo.remove();
  }
});
