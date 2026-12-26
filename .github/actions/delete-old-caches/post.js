const { spawnSync } = require("node:child_process");
const path = require("node:path");

const script = path.join(__dirname, "../../../script/delete-old-caches");
const result = spawnSync(script, ["--keep-newest", process.env["INPUT_CACHE-KEY"]], {
  env: { ...process.env, GH_TOKEN: process.env.INPUT_TOKEN },
  stdio: "inherit",
});
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
