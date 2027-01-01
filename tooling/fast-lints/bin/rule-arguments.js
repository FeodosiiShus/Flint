import { forceWarnArguments } from "../src/code-rules.js";

const tool = process.argv[2];
if (!["clippy", "rustc", "dylint"].includes(tool)) {
  process.stderr.write(`error: rule-arguments.js expects clippy, rustc or dylint, not ${tool ?? "nothing"}\n`);
  process.exitCode = 2;
} else {
  process.stdout.write(`${forceWarnArguments(tool).join("\n")}\n`);
}
