import { spawn } from "node:child_process";
import { homedir } from "node:os";
import path from "node:path";

const INSTALL_HINTS = new Map([
  ["rustfmt", "rustup component add rustfmt"],
  ["ast-grep", "brew install ast-grep"],
  ["loq", "cargo install --locked loq --version 0.2.0"],
  ["lizard", "pipx install lizard==1.26.2"],
]);

function environment() {
  const home = process.env.HOME ?? homedir();
  const extra = [path.join(home, ".cargo", "bin"), path.join(home, ".local", "bin")];
  const current = process.env.PATH;
  const PATH = current ? [...extra, current].join(path.delimiter) : extra.join(path.delimiter);
  return { ...process.env, PATH };
}

/** A linter that this machine doesn't have. The checks of the pull request run it anyway. */
export class MissingLinter extends Error {}

function missingCommand(command) {
  const hint = INSTALL_HINTS.get(command);
  if (hint === undefined) {
    return new Error(`${command} is not installed`);
  }
  return new MissingLinter(`${command} is not installed; install ${command} with ${hint}`);
}

function startFailure(command, error) {
  if (error.code === "ENOENT") {
    return missingCommand(command);
  }
  return new Error(`${command} failed: ${error.message}`);
}

export async function run(command, args, { cwd, input, timeoutMs = 15000 } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd, env: environment(), stdio: ["pipe", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    const timer = setTimeout(() => {
      child.kill();
      reject(new Error(`${command} timed out after ${timeoutMs}ms`));
    }, timeoutMs);
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
    });
    child.stderr.on("data", (chunk) => {
      stderr += chunk;
    });
    child.stdin.on("error", () => {});
    child.on("error", (error) => {
      clearTimeout(timer);
      reject(startFailure(command, error));
    });
    child.on("close", (status) => {
      clearTimeout(timer);
      resolve({ status: status ?? 1, stdout, stderr });
    });
    if (input === undefined) {
      child.stdin.end();
    } else {
      child.stdin.end(input);
    }
  });
}
